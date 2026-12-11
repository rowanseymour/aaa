//! The sun's colours and dimmer through a match: the map's sun as the match
//! began, carrying on any change it was saved part-way through, then each
//! change triggers make ([lighting](../../../docs/spec/lighting.toml)).
//!
//! Worked out afresh from those whenever it's asked for, so a player who
//! joins late sees what the others do, and a save keeps it as it stands.

use tgmap::Sun;

use crate::{DimmerChange, SunChange, World};

/// A sun's diffuse, ambient and specular colours.
pub type Colours = [[f32; 3]; 3];

/// Where the sun starts from in a match.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Sunlight {
    /// The colours the map's sun showed as the match began, and a change
    /// of them it was saved part-way through: the colours it was heading
    /// for and its seconds left.
    colours: Colours,
    heading: Option<(Colours, f32)>,
    /// Likewise its dimmer, and the value a change was heading for.
    dimmer: f32,
    dimming: Option<(f32, f32)>,
    /// The game time the match began at, from which those changes carry on.
    began: f32,
}

/// Where a value has got to `now` from `start`, given the changes made to
/// it, each its time, the value it heads for and its seconds to get there:
/// each runs from wherever the last had got to until the next starts. Also
/// the value it's heading for and the seconds left to get there.
fn changed<T: Copy>(
    start: T,
    changes: &[(f32, T, f32)],
    now: f32,
    mix: impl Fn(T, T, f32) -> T,
) -> (T, T, f32) {
    let mut shown = start;
    let mut heading = start;
    let mut left = 0.0;
    for (i, &(from, to, seconds)) in changes.iter().enumerate() {
        let until = changes.get(i + 1).map_or(now, |next| next.0).min(now);
        let t = match seconds > 0.0 {
            true => ((until - from) / seconds).clamp(0.0, 1.0),
            false => 1.0,
        };
        shown = mix(shown, to, t);
        heading = to;
        left = (from + seconds - now).max(0.0);
    }
    (shown, heading, left)
}

/// `a` moved `t` of the way to `b`.
fn mix(a: Colours, b: Colours, t: f32) -> Colours {
    std::array::from_fn(|i| std::array::from_fn(|c| a[i][c] + (b[i][c] - a[i][c]) * t))
}

impl Sunlight {
    pub(crate) fn new(sun: &Sun, began: f32) -> Sunlight {
        Sunlight {
            colours: [sun.diffuse, sun.ambient, sun.specular],
            heading: (sun.color_fade_time > 0.0).then_some((
                [sun.target_diffuse, sun.target_ambient, sun.target_specular],
                sun.color_fade_time,
            )),
            dimmer: sun.dimmer,
            dimming: (sun.dimmer_fade_time > 0.0)
                .then_some((sun.target_dimmer, sun.dimmer_fade_time)),
            began,
        }
    }

    /// `sun` with the colours and dimmer as they stand at `now`, given the
    /// match's `changes` and `dimmers` and the `presets` they name.
    fn light(
        &self,
        sun: &mut Sun,
        presets: &std::collections::HashMap<tgdata::Id, Colours>,
        changes: &[SunChange],
        dimmers: &[DimmerChange],
        now: f32,
    ) {
        let own = (self.heading).map(|(to, seconds)| (self.began, to, seconds));
        // One naming no sun definition does nothing.
        let made = (changes.iter()).filter_map(|c| Some((c.at, *presets.get(&c.sun)?, c.seconds)));
        let changes: Vec<_> = own.into_iter().chain(made).collect();
        let (shown, heading, left) = changed(self.colours, &changes, now, mix);
        [sun.diffuse, sun.ambient, sun.specular] = shown;
        [sun.target_diffuse, sun.target_ambient, sun.target_specular] = heading;
        sun.color_fade_time = left;

        let own = (self.dimming).map(|(to, seconds)| (self.began, to, seconds));
        let made = (dimmers.iter()).map(|c| (c.at, c.value, c.seconds));
        let changes: Vec<_> = own.into_iter().chain(made).collect();
        let (dimmer, heading, left) =
            changed(self.dimmer, &changes, now, |a, b, t| a + (b - a) * t);
        (sun.dimmer, sun.target_dimmer, sun.dimmer_fade_time) = (dimmer, heading, left);
    }
}

impl World {
    /// Sets `sun`'s colours and dimmer, and any change of them under way,
    /// to where they stand at game time `now`, leaving the rest of it.
    pub fn light(&self, sun: &mut Sun, now: f32) {
        let t = &self.triggers;
        let presets = &self.rules.suns;
        (self.sunlight).light(sun, presets, &t.suns, &t.dimmers, now);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use tgdata::Id;

    use super::*;

    const DAY: Colours = [[1.0; 3], [0.8; 3], [0.0; 3]];
    const DUSK: Colours = [[0.8; 3], [0.6; 3], [0.0; 3]];
    const NIGHT: Colours = [[0.4; 3], [0.4; 3], [0.2; 3]];

    fn presets() -> HashMap<Id, Colours> {
        [("sun_dusk".into(), DUSK), ("sun_night".into(), NIGHT)].into()
    }

    fn day() -> Sun {
        let [diffuse, ambient, specular] = DAY;
        Sun {
            version: 1,
            updatable: tgck::map::Updatable { version: 1, id: -1 },
            direction: [0.0, 0.0, -1.0],
            diffuse,
            ambient,
            specular,
            target_diffuse: diffuse,
            target_ambient: ambient,
            target_specular: specular,
            color_fade_time: 0.0,
            dimmer: 1.0,
            target_dimmer: 1.0,
            dimmer_fade_time: 0.0,
            last_update_time: 0.0,
            overlays: None,
        }
    }

    /// The sun at `now` from `start`, begun at `began`.
    fn lit(start: Sun, began: f32, suns: &[SunChange], dimmers: &[DimmerChange], now: f32) -> Sun {
        let mut sun = start.clone();
        Sunlight::new(&start, began).light(&mut sun, &presets(), suns, dimmers, now);
        sun
    }

    fn colours(sun: &Sun) -> Colours {
        [sun.diffuse, sun.ambient, sun.specular]
    }

    fn heading(sun: &Sun) -> Colours {
        [sun.target_diffuse, sun.target_ambient, sun.target_specular]
    }

    fn dim(value: f32, at: f32, seconds: f32) -> DimmerChange {
        DimmerChange { value, at, seconds }
    }

    fn change(sun: &str, at: f32, seconds: f32) -> SunChange {
        SunChange {
            sun: sun.into(),
            at,
            seconds,
        }
    }

    fn near(a: Colours, b: Colours) -> bool {
        (a.iter().flatten().zip(b.iter().flatten())).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn the_dimmer_moves_from_the_maps_to_each_change_in_turn() {
        let half = Sun {
            dimmer: 0.5,
            target_dimmer: 0.5,
            ..day()
        };
        let sun = lit(half.clone(), 0.0, &[], &[], 30.0);
        assert_eq!(
            (sun.dimmer, sun.target_dimmer, sun.dimmer_fade_time),
            (0.5, 0.5, 0.0)
        );
        let changes = [dim(1.0, 10.0, 10.0), dim(0.0, 15.0, 0.0)];
        let sun = lit(half.clone(), 0.0, &[], &changes[..1], 15.0);
        assert!(
            close(sun.dimmer, 0.75) && sun.target_dimmer == 1.0,
            "{sun:?}"
        );
        assert!(close(sun.dimmer_fade_time, 5.0));
        // The second starts from where the first had got to, at once.
        let sun = lit(half.clone(), 0.0, &[], &changes, 16.0);
        assert_eq!(
            (sun.dimmer, sun.target_dimmer, sun.dimmer_fade_time),
            (0.0, 0.0, 0.0)
        );
        let changes = [dim(1.0, 10.0, 10.0), dim(0.25, 15.0, 10.0)];
        let sun = lit(half, 0.0, &[], &changes, 20.0);
        assert!(close(sun.dimmer, 0.75 + (0.25 - 0.75) * 0.5), "{sun:?}");
    }

    #[test]
    fn the_maps_own_changes_under_way_carry_on_from_when_the_match_began() {
        let [diffuse, ambient, specular] = NIGHT;
        let saved = Sun {
            target_diffuse: diffuse,
            target_ambient: ambient,
            target_specular: specular,
            color_fade_time: 10.0,
            target_dimmer: 0.0,
            dimmer_fade_time: 10.0,
            ..day()
        };
        // A game saved 1000 seconds in.
        let sun = lit(saved.clone(), 1000.0, &[], &[], 1005.0);
        assert!(near(colours(&sun), mix(DAY, NIGHT, 0.5)), "{sun:?}");
        assert!(near(heading(&sun), NIGHT));
        assert!(close(sun.color_fade_time, 5.0));
        assert!(
            close(sun.dimmer, 0.5) && close(sun.dimmer_fade_time, 5.0),
            "{sun:?}"
        );
        let sun = lit(saved, 1000.0, &[], &[], 1020.0);
        assert!(near(colours(&sun), NIGHT));
        assert_eq!(
            (sun.color_fade_time, sun.dimmer, sun.dimmer_fade_time),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn a_late_look_sees_each_change_from_where_the_last_left_it() {
        // Dusk at once, then night over an hour: half an hour in it's
        // halfway from dusk, wherever it was first looked at.
        let changes = [
            change("sun_dusk", 0.0, 0.0),
            change("sun_night", 0.0, 3600.0),
        ];
        let sun = lit(day(), 0.0, &changes, &[], 1800.0);
        assert!(near(colours(&sun), mix(DUSK, NIGHT, 0.5)), "{sun:?}");
        assert!(near(heading(&sun), NIGHT));
        assert!(close(sun.color_fade_time, 1800.0));
    }

    #[test]
    fn a_change_starts_from_where_one_under_way_has_got_to() {
        let changes = [
            change("sun_night", 0.0, 100.0),
            change("sun_dusk", 50.0, 0.0),
        ];
        let sun = lit(day(), 0.0, &changes, &[], 60.0);
        assert!(near(colours(&sun), DUSK) && sun.color_fade_time == 0.0);
        let changes = [
            change("sun_night", 0.0, 100.0),
            change("sun_dusk", 50.0, 100.0),
        ];
        let halfway = mix(DAY, NIGHT, 0.5);
        let sun = lit(day(), 0.0, &changes, &[], 100.0);
        assert!(near(colours(&sun), mix(halfway, DUSK, 0.5)));
    }

    #[test]
    fn a_change_naming_no_sun_leaves_one_under_way_going() {
        let changes = [
            change("sun_night", 0.0, 100.0),
            change("sun_typo", 10.0, 0.0),
        ];
        let sun = lit(day(), 0.0, &changes, &[], 50.0);
        assert!(near(colours(&sun), mix(DAY, NIGHT, 0.5)));
    }

    #[test]
    fn the_rest_of_the_sun_is_left_as_it_was() {
        let start = Sun {
            direction: [0.41, 0.41, -0.82],
            last_update_time: 7.0,
            ..day()
        };
        let sun = lit(start, 0.0, &[change("sun_night", 0.0, 0.0)], &[], 1.0);
        assert_eq!(sun.direction, [0.41, 0.41, -0.82]);
        assert_eq!(sun.last_update_time, 7.0);
        assert!(near(colours(&sun), NIGHT));
    }
}
