//! The sun's colours and dimmer changing during a match, as triggers turn
//! the colours to a sun definition's and move the dimmer: see
//! [`tgsim::SunChange`] and [`tgsim::DimmerChange`].
//!
//! What the sun shows is worked out afresh from the map's own sun and every
//! change the match has made, so a player who joins late sees what the
//! others do.

use std::collections::HashMap;

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use tgdata::GameData;
use tgdata::Id;

use crate::{Loaded, Sim};

/// A sun's diffuse, ambient and specular colours.
type Colours = [[f32; 3]; 3];

/// Below this the dimmer switches the light off
/// ([lighting](../../../docs/spec/lighting.toml#dimmer-scaling)).
const DARK: f32 = 0.01;

/// Where the sun's colours and dimmer start from, and the sun definitions
/// changes name.
#[derive(Resource)]
pub(crate) struct Sunlight {
    presets: HashMap<Id, Colours>,
    /// The colours shown at the start.
    start: Colours,
    /// A change the start was part-way through: the colours it was heading
    /// for and its seconds left.
    heading: Option<(Colours, f32)>,
    /// How many of the match's changes come before the start, and so don't
    /// count.
    skipped: usize,
    /// The dimmer at the start, and a change of it the map was saved
    /// part-way through: its value to reach and seconds left.
    dimmer: f32,
    dimming: Option<(f32, f32)>,
    /// What the light is multiplied by while the match is paused.
    paused: f32,
    /// What was last shown: the colours, the dimmer, and whether paused.
    shown: Option<(Colours, f32, bool)>,
}

/// Where a value has got to `now` from `start`, given the changes made to
/// it, each its time, the value it heads for and its seconds to get there:
/// each runs from wherever the last had got to until the next starts. Also
/// the value it's heading for.
fn changed<T: Copy>(
    start: T,
    changes: &[(f32, T, f32)],
    now: f32,
    mix: impl Fn(T, T, f32) -> T,
) -> (T, T) {
    let mut shown = start;
    let mut heading = start;
    for (i, &(from, to, seconds)) in changes.iter().enumerate() {
        let until = changes.get(i + 1).map_or(now, |next| next.0).min(now);
        let t = match seconds > 0.0 {
            true => ((until - from) / seconds).clamp(0.0, 1.0),
            false => 1.0,
        };
        shown = mix(shown, to, t);
        heading = to;
    }
    (shown, heading)
}

impl Sunlight {
    /// Starts from the map's own sun, carrying on any change it was saved
    /// part-way through.
    pub(crate) fn new(game: &GameData, sun: &tgck::map::Sun) -> Sunlight {
        let presets = (game.sun_presets().into_iter())
            .filter_map(|p| Some((p.ids?, [p.diffuse, p.ambient, p.specular])))
            .collect();
        let heading = (sun.color_fade_time > 0.0).then_some((
            [sun.target_diffuse, sun.target_ambient, sun.target_specular],
            sun.color_fade_time,
        ));
        let dimming =
            (sun.dimmer_fade_time > 0.0).then_some((sun.target_dimmer, sun.dimmer_fade_time));
        Sunlight {
            presets,
            start: [sun.diffuse, sun.ambient, sun.specular],
            heading,
            skipped: 0,
            dimmer: sun.dimmer,
            dimming,
            paused: game.paused_dimmer(),
            shown: None,
        }
    }

    /// Shows `colours` at once from now on, until the match changes them
    /// again: the match's `changes` so far no longer count. The dimmer
    /// goes on as it was.
    pub(crate) fn set(&mut self, colours: Colours, changes: usize) {
        self.start = colours;
        self.heading = None;
        self.skipped = changes;
        self.shown = None;
    }

    /// The colours shown `now` seconds into the match, given its changes,
    /// and those they're heading for.
    fn at(&self, changes: &[tgsim::SunChange], now: f32) -> (Colours, Colours) {
        // One naming no sun definition does nothing.
        let own = self.heading.map(|(to, seconds)| (0.0, to, seconds));
        let made = (changes.iter().skip(self.skipped)).filter_map(|c| {
            let to = *self.presets.get(&c.sun)?;
            Some((c.at as f32 * tgsim::TICK, to, c.seconds))
        });
        let changes: Vec<_> = own.into_iter().chain(made).collect();
        changed(self.start, &changes, now, mix)
    }

    /// The dimmer `now` seconds into the match, given its changes, and the
    /// value it's heading for.
    fn dimmer_at(&self, changes: &[tgsim::DimmerChange], now: f32) -> (f32, f32) {
        let own = self.dimming.map(|(to, seconds)| (0.0, to, seconds));
        let made = (changes.iter()).map(|c| (c.at as f32 * tgsim::TICK, c.value, c.seconds));
        let changes: Vec<_> = own.into_iter().chain(made).collect();
        changed(self.dimmer, &changes, now, |a, b, t| a + (b - a) * t)
    }
}

/// `colours` with all their light multiplied `by` a dimmer, or none at all
/// for one too low to light anything.
fn dimmed(colours: Colours, by: f32) -> Colours {
    let by = if by < DARK { 0.0 } else { by };
    colours.map(|c| c.map(|v| v * by))
}

/// `a` moved `t` of the way to `b`.
fn mix(a: Colours, b: Colours, t: f32) -> Colours {
    std::array::from_fn(|i| std::array::from_fn(|c| a[i][c] + (b[i][c] - a[i][c]) * t))
}

/// Lights the match with the sun's colours and dimmer as its changes have
/// left them, showing night effects while it's dark enough, and darker
/// while it's paused. Portraits take the colours undimmed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn follow(
    mut commands: Commands,
    stage: Option<ResMut<tgrender::portrait::Stage>>,
    sim: Res<Sim>,
    orders: Option<Res<crate::Orders>>,
    mut loaded: ResMut<Loaded>,
    mut sunlight: ResMut<Sunlight>,
    mut effects: ResMut<crate::effects::Effects>,
    fixed: Res<Time<Fixed>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    // The menu's backdrop has a sun of its own, still up as the match starts.
    mut lights: Query<
        &mut DirectionalLight,
        (Without<RenderLayers>, Without<crate::backdrop::Backdrop>),
    >,
) {
    let now = (sim.0.ticks as f32 + fixed.overstep_fraction()) * tgsim::TICK;
    let (shown, heading) = sunlight.at(&sim.0.triggers.suns, now);
    let (dimmer, dimming_to) = sunlight.dimmer_at(&sim.0.triggers.dimmers, now);
    let paused = orders.is_some_and(|o| o.paused());
    if sunlight.shown == Some((shown, dimmer, paused)) {
        return;
    }
    sunlight.shown = Some((shown, dimmer, paused));
    let [diffuse, ambient_color, specular] = shown;
    let sun = &mut loaded.map.sun;
    (sun.diffuse, sun.ambient, sun.specular) = (diffuse, ambient_color, specular);
    [sun.target_diffuse, sun.target_ambient, sun.target_specular] = heading;
    (sun.dimmer, sun.target_dimmer) = (dimmer, dimming_to);
    effects.set_night(loaded.game.night(diffuse));
    if let Some(mut stage) = stage {
        stage.sun(&mut commands, diffuse, ambient_color);
    }
    // Night effects go by the sun's colours, not by how it's dimmed.
    let by = dimmer * if paused { sunlight.paused } else { 1.0 };
    let [diffuse, ambient_color, _] = dimmed(shown, by);
    for mut light in &mut lights {
        tgrender::light::color_lights(&mut light, &mut ambient, diffuse, ambient_color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Colours = [[1.0; 3], [0.8; 3], [0.0; 3]];
    const DUSK: Colours = [[0.8; 3], [0.6; 3], [0.0; 3]];
    const NIGHT: Colours = [[0.4; 3], [0.4; 3], [0.2; 3]];

    fn sunlight() -> Sunlight {
        Sunlight {
            presets: [("sun_dusk".into(), DUSK), ("sun_night".into(), NIGHT)].into(),
            start: DAY,
            heading: None,
            skipped: 0,
            dimmer: 1.0,
            dimming: None,
            paused: 0.8,
            shown: None,
        }
    }

    fn dim(value: f32, at_seconds: f32, seconds: f32) -> tgsim::DimmerChange {
        tgsim::DimmerChange {
            value,
            at: (at_seconds / tgsim::TICK).round() as u64,
            seconds,
        }
    }

    fn change(sun: &str, at_seconds: f32, seconds: f32) -> tgsim::SunChange {
        tgsim::SunChange {
            sun: sun.into(),
            at: (at_seconds / tgsim::TICK).round() as u64,
            seconds,
        }
    }

    fn near(a: Colours, b: Colours) -> bool {
        (a.iter().flatten().zip(b.iter().flatten())).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn a_dimmer_scales_every_colour() {
        assert!(near(dimmed(DAY, 0.8), [[0.8; 3], [0.64; 3], [0.0; 3]]));
        assert!(near(dimmed(DUSK, 1.0), DUSK));
    }

    #[test]
    fn a_dimmer_too_low_switches_the_light_off() {
        assert!(near(dimmed(DAY, 0.009), [[0.0; 3]; 3]));
        assert!(dimmed(DAY, 0.01)[0][0] > 0.0);
    }

    #[test]
    fn the_dimmer_moves_from_the_maps_to_each_change_in_turn() {
        let light = Sunlight {
            dimmer: 0.5,
            ..sunlight()
        };
        assert_eq!(light.dimmer_at(&[], 30.0), (0.5, 0.5));
        let changes = [dim(1.0, 10.0, 10.0), dim(0.0, 15.0, 0.0)];
        let (at, to) = light.dimmer_at(&changes[..1], 15.0);
        assert!((at - 0.75).abs() < 1e-4 && to == 1.0, "{at}");
        // The second starts from where the first had got to, at once.
        assert_eq!(light.dimmer_at(&changes, 16.0), (0.0, 0.0));
        let changes = [dim(1.0, 10.0, 10.0), dim(0.25, 15.0, 10.0)];
        let (at, _) = light.dimmer_at(&changes, 20.0);
        assert!((at - (0.75 + (0.25 - 0.75) * 0.5)).abs() < 1e-4, "{at}");
    }

    #[test]
    fn the_maps_own_dimmer_change_under_way_carries_on_and_colours_set_leave_it() {
        let mut light = Sunlight {
            dimming: Some((0.0, 10.0)),
            ..sunlight()
        };
        light.set(DUSK, 0);
        let (at, to) = light.dimmer_at(&[], 5.0);
        assert!((at - 0.5).abs() < 1e-4 && to == 0.0, "{at}");
    }

    #[test]
    fn a_late_look_sees_each_change_from_where_the_last_left_it() {
        // Dusk at once, then night over an hour: half an hour in it's
        // halfway from dusk, wherever it was first looked at.
        let changes = [
            change("sun_dusk", 0.0, 0.0),
            change("sun_night", 0.0, 3600.0),
        ];
        let (shown, heading) = sunlight().at(&changes, 1800.0);
        assert!(near(shown, mix(DUSK, NIGHT, 0.5)), "{shown:?}");
        assert!(near(heading, NIGHT));
    }

    #[test]
    fn a_change_starts_from_where_one_under_way_has_got_to() {
        let changes = [
            change("sun_night", 0.0, 100.0),
            change("sun_dusk", 50.0, 0.0),
        ];
        assert!(near(sunlight().at(&changes, 60.0).0, DUSK));
        let changes = [
            change("sun_night", 0.0, 100.0),
            change("sun_dusk", 50.0, 100.0),
        ];
        let halfway = mix(DAY, NIGHT, 0.5);
        assert!(near(
            sunlight().at(&changes, 100.0).0,
            mix(halfway, DUSK, 0.5)
        ));
    }

    #[test]
    fn a_change_naming_no_sun_leaves_one_under_way_going() {
        let changes = [
            change("sun_night", 0.0, 100.0),
            change("sun_typo", 10.0, 0.0),
        ];
        assert!(near(sunlight().at(&changes, 50.0).0, mix(DAY, NIGHT, 0.5)));
    }

    #[test]
    fn colours_set_outright_stand_until_the_next_change() {
        let mut light = sunlight();
        let mut changes = vec![change("sun_night", 0.0, 0.0)];
        light.set(DUSK, changes.len());
        assert!(near(light.at(&changes, 10.0).0, DUSK));
        changes.push(change("sun_night", 20.0, 0.0));
        assert!(near(light.at(&changes, 30.0).0, NIGHT));
    }

    #[test]
    fn the_maps_own_change_under_way_carries_on() {
        let light = Sunlight {
            heading: Some((NIGHT, 10.0)),
            ..sunlight()
        };
        assert!(near(light.at(&[], 5.0).0, mix(DAY, NIGHT, 0.5)));
        assert!(near(light.at(&[], 20.0).0, NIGHT));
    }
}
