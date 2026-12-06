//! The weather falling over the part of the map on screen: the map's own,
//! or as a trigger last changed it
//! ([effects](../../../docs/spec/effects.toml#weather-sources)). It's
//! only something to see, and plays no sound.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::camera::primitives::{Frustum, Sphere};
use bevy::prelude::*;
use tgdata::{Id, Wind};
use tgrender::MapAssets;
use tgrender::camera::RtsCamera;
use tgrender::screen::{Blocks, Standing};
use tgrender::space::{map_point, world};
use tgsim::Scripted;

use crate::random::Random;
use crate::{Drawn, Loaded, Screen, Sim};

/// The most copies that fall at once.
const MOST: usize = 128;

/// What the wind's push is multiplied by, as units a second.
const PUSH: f32 = 300.0;

pub(crate) struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Match), start).add_systems(
            Update,
            (
                fall.run_if(resource_exists::<Blocks>),
                drift_water,
            )
                .run_if(in_state(Screen::Match))
                .run_if(resource_exists::<Weather>),
        );
    }
}

/// What weather is falling, and the wind blowing it.
#[derive(Resource)]
struct Weather {
    kinds: Arc<HashMap<Id, tgdata::Weather>>,
    wind: Wind,
    /// How fast the wind blows now.
    speed: f32,
    /// Whether the wind's speed changes, as it does with the terrain's
    /// extra quality on.
    gusts: bool,
    /// The lowest the ground can be.
    floor: f32,
    /// How far the wind has carried the water's texture, in repeats, kept
    /// within one.
    drift: [f32; 2],
    /// The weather falling, as triggers last left it.
    falling: Option<Id>,
    /// What's drawn of it: its weather and model's height; `None` until
    /// it's first drawn.
    drawn: Option<Option<(tgdata::Weather, f32)>>,
    /// How many of what triggers have shown have been looked at.
    seen: usize,
    rng: Random,
}

/// A copy of the weather's model, falling this fast a second, in game
/// space.
#[derive(Component)]
struct Drop {
    fall: Vec3,
}

/// Starts with the map's own weather, the wind at its fastest.
fn start(mut commands: Commands, loaded: Res<Loaded>) {
    let game = &loaded.game;
    let wind = game.wind(&loaded.map.terrain.biome);
    commands.insert_resource(Weather {
        kinds: game.weathers(),
        wind,
        speed: wind.speeds[1],
        gusts: game.interface_vars().flag("TerrainExtraQuality", true),
        floor: game.elevations()[0],
        drift: [0.0; 2],
        falling: loaded.map.weather.clone(),
        drawn: None,
        seen: 0,
        rng: Random::of_launch(),
    });
}

/// Carries the water's texture along with the wind, which only blows
/// while its speed changes.
fn drift_water(
    mut weather: ResMut<Weather>,
    time: Res<Time<Virtual>>,
    mut waters: ResMut<Assets<tgrender::water::WaterMaterial>>,
) {
    let seconds = time.delta_secs();
    if !weather.gusts || seconds == 0.0 {
        return;
    }
    weather.drift = drifted(&weather.wind, weather.speed, weather.drift, seconds);
    for (_, water) in waters.iter_mut() {
        water.extension.drift = Vec2::from(weather.drift);
    }
}

/// Where the water's texture carried `drift` repeats has got to after
/// `seconds` more of the wind blowing at `speed`.
fn drifted(wind: &Wind, speed: f32, drift: [f32; 2], seconds: f32) -> [f32; 2] {
    let [dx, dy] = wind.direction;
    let on = |at: f32, d: f32| (at + d * speed * seconds).rem_euclid(1.0);
    [on(drift[0], dx), on(drift[1], dy)]
}

/// How many copies fall at once with `seen` blocks in view or near.
fn wanted(density: f32, seen: usize) -> usize {
    ((density * seen as f32) as usize).min(MOST)
}

/// The wind's speed `seconds` after it was at `speed`, changed by `r`, in
/// `0..1`, of the most it can change either way.
fn gust(wind: &Wind, speed: f32, seconds: f32, r: f32) -> f32 {
    let [slowest, fastest] = wind.speeds;
    (speed + (r * 2.0 - 1.0) * wind.change * seconds).clamp(slowest, fastest)
}

/// How a copy falls, in game space: down at `speed`, pushed sideways by
/// the wind blowing at `wind_speed`, of which it takes `share`, then tilted
/// from that by `tilt` radians towards `towards` radians about the
/// vertical.
fn velocity(speed: f32, wind: &Wind, wind_speed: f32, share: f32, tilt: f32, towards: f32) -> Vec3 {
    let [dx, dy] = wind.direction;
    let push = -Vec2::new(dx, dy) * wind_speed * share * PUSH;
    let straight = Vec3::new(push.x, push.y, -speed);
    let axis = Vec3::new(-towards.sin(), towards.cos(), 0.0);
    Quat::from_axis_angle(axis, tilt) * straight
}

/// Whether a copy at `height` has fallen through the ground: below `floor`
/// by more than its model's `height`.
fn fallen(at: f32, floor: f32, height: f32) -> bool {
    at < floor - height
}

/// The height a copy starts from: from 0 up to the top of the column, to
/// fill it at once, or the top of the fall.
fn start_height(weather: &tgdata::Weather, height: f32, filling: bool, r: f32) -> f32 {
    match filling {
        true => r * (weather.fall_height + height),
        false => weather.fall_height,
    }
}

impl Weather {
    /// A copy of the weather dropped at a random spot over a random block of
    /// `seen`, `size` across: where in the game's space, and how it falls.
    fn drop(
        &mut self,
        weather: &tgdata::Weather,
        height: f32,
        seen: &[[f32; 2]],
        size: f32,
        filling: bool,
    ) -> Option<(Vec3, Vec3)> {
        let rng = &mut self.rng;
        let last = seen.len().checked_sub(1)?;
        let block = seen[((rng.next() * seen.len() as f32) as usize).min(last)];
        let x = block[0] + rng.next() * size;
        let y = block[1] + rng.next() * size;
        let z = start_height(weather, height, filling, rng.next());
        let speed = weather.fall_speed * (0.9 + 0.2 * rng.next());
        let tilt = (weather.fall_angle_range * rng.next()).to_radians();
        let towards = std::f32::consts::TAU * rng.next();
        let fall = velocity(speed, &self.wind, self.speed, weather.wind, tilt, towards);
        Some((Vec3::new(x, y, z), fall))
    }
}

/// Where a copy at `at` in game space stands, turned about the map's y
/// axis alone to lean along its `fall`'s slant in x.
fn placed(at: Vec3, fall: Vec3) -> Transform {
    let down = world(0.0, 0.0, -1.0);
    let along = world(fall.x, 0.0, fall.z).normalize_or(down);
    Transform::from_translation(world(at.x, at.y, at.z))
        .with_rotation(Quat::from_rotation_arc(down, along))
}

/// Follows the weather triggers change, and moves each copy of it on,
/// dropping it afresh as it falls through the ground or leaves the view.
#[allow(clippy::too_many_arguments)]
fn fall(
    mut commands: Commands,
    mut weather: ResMut<Weather>,
    sim: Res<Sim>,
    blocks: Res<Blocks>,
    mut drawn: ResMut<Drawn>,
    mut assets: MapAssets,
    time: Res<Time<Virtual>>,
    cameras: Query<(&Camera, &Frustum), With<RtsCamera>>,
    mut drops: Query<(Entity, &mut Drop, &mut Transform)>,
) {
    let shown = &sim.0.triggers.shown;
    let changed =
        (shown.get(weather.seen..).unwrap_or_default().iter().rev()).find_map(|s| {
            match &s.scripted {
                Scripted::Weather(id) => Some(id.clone()),
                _ => None,
            }
        });
    weather.seen = shown.len();
    if let Some(id) = changed {
        weather.falling = Some(id);
        weather.drawn = None;
    }
    let seconds = time.delta_secs();
    // Paused, it hangs still, and none is dropped afresh.
    let paused = time.is_paused();
    if weather.gusts {
        let r = weather.rng.next();
        weather.speed = gust(&weather.wind, weather.speed, seconds, r);
    }
    // A switch takes the old weather away at once, and fills the view with
    // the new.
    let switched = weather.drawn.is_none();
    if switched {
        for (e, ..) in &drops {
            commands.entity(e).despawn();
        }
        let kind = weather.falling.as_ref().and_then(|id| {
            let kind = weather.kinds.get(id).cloned();
            if kind.is_none() {
                warn!("no weather {id}");
            }
            kind
        });
        let kind = kind.map(|k| {
            let height = drawn
                .0
                .extent(&k.model)
                .map_or(0.0, |[low, high]| (high - low).max(0.0));
            (k, height)
        });
        weather.drawn = Some(kind);
    }
    let Some(Some((kind, height))) = weather.drawn.clone() else {
        return;
    };
    let seen = blocks.seen();
    let size = blocks.size();
    let wanted = wanted(kind.density, seen.len());
    let frustum = cameras.iter().find(|(c, _)| c.is_active).map(|(_, f)| f);
    let radius = drawn.0.radius(&kind.model);
    let mut falling = if switched { 0 } else { drops.iter().len() };
    if !switched {
        for (e, mut drop, mut transform) in &mut drops {
            let [x, y] = map_point(transform.translation);
            let at = Vec3::new(x, y, transform.translation.y) + drop.fall * seconds;
            let landed = fallen(at.z, weather.floor, height);
            let point = world(at.x, at.y, at.z);
            let gone = frustum.is_some_and(|f| {
                let sphere = Sphere {
                    center: point.into(),
                    radius,
                };
                !f.intersects_sphere(&sphere, true) && blocks.standing(point) != Standing::InView
            });
            if landed && falling > wanted {
                commands.entity(e).despawn();
                falling -= 1;
                continue;
            }
            if gone && paused {
                commands.entity(e).despawn();
                falling -= 1;
                continue;
            }
            if landed || gone {
                let Some((fresh, fall)) = weather.drop(&kind, height, &seen, size, gone) else {
                    continue;
                };
                drop.fall = fall;
                *transform = placed(fresh, fall);
                continue;
            }
            *transform = placed(at, drop.fall);
        }
    }
    if paused {
        return;
    }
    let mut models = assets.models();
    for _ in falling..wanted {
        let Some((at, fall)) = weather.drop(&kind, height, &seen, size, true) else {
            break;
        };
        let spawned = drawn.0.spawn_effect(
            &mut commands,
            &mut models,
            &kind.model,
            &[],
            placed(at, fall),
        );
        let Some(e) = spawned else {
            // One that can't be drawn won't be next time either.
            weather.drawn = Some(None);
            break;
        };
        commands
            .entity(e)
            .insert((Drop { fall }, DespawnOnExit(Screen::Match)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rain() -> tgdata::Weather {
        tgdata::Weather {
            model: "weather/rain/RainHeavy.nif".into(),
            density: 2.0,
            fall_height: 30.0,
            fall_angle_range: 5.0,
            fall_speed: 40.0,
            wind: 1.0,
        }
    }

    #[test]
    fn the_water_drifts_about_a_tile_a_minute() {
        // `lighting#water-scroll`: 8 units a repeat, so 0.02 to 0.04 units
        // a second.
        let [x, y] = drifted(&wind(), 0.3, [0.0; 2], 60.0);
        let units = (x * x + y * y).sqrt() * 8.0;
        assert!((1.0..1.2).contains(&units), "{units}");
        // Kept within one repeat.
        assert!(drifted(&wind(), 0.6, [0.999, 0.0], 1.0)[0] < 0.01);
    }

    /// The stock terrain sets' wind.
    fn wind() -> Wind {
        let long = 1.25f32.sqrt();
        Wind {
            direction: [1.0 / long / 128.0, 0.5 / long / 128.0],
            speeds: [0.3, 0.6],
            change: 0.02,
        }
    }

    #[test]
    fn as_many_fall_as_the_blocks_in_view_call_for_up_to_a_most() {
        assert_eq!(wanted(2.0, 10), 20);
        assert_eq!(wanted(1.5, 3), 4);
        assert_eq!(wanted(2.0, 64), 128);
        assert_eq!(wanted(2.0, 200), MOST);
        assert_eq!(wanted(1.0, 0), 0);
    }

    #[test]
    fn the_wind_pushes_rain_towards_minus_x_and_y() {
        let fell = velocity(40.0, &wind(), 0.6, 1.0, 0.0, 0.0);
        assert!((fell.x + 1.2577).abs() < 1e-3, "{fell}");
        assert!((fell.y + 0.6288).abs() < 1e-3, "{fell}");
        assert_eq!(fell.z, -40.0);
        // Snow takes half of it.
        let snow = velocity(6.0, &wind(), 0.6, 0.5, 0.0, 0.0);
        assert!((snow.x - fell.x / 2.0).abs() < 1e-4);
    }

    #[test]
    fn a_tilt_turns_the_fall_from_straight_down_by_its_angle() {
        let still = Wind::default();
        let tilt = 5f32.to_radians();
        let fell = velocity(40.0, &still, 0.0, 1.0, tilt, 1.0);
        let angle = fell.angle_between(Vec3::NEG_Z);
        assert!((angle - tilt).abs() < 1e-4, "{angle}");
        assert!((fell.length() - 40.0).abs() < 1e-3);
    }

    #[test]
    fn the_wind_changes_within_its_limits() {
        let w = wind();
        assert!((gust(&w, 0.5, 1.0, 1.0) - 0.52).abs() < 1e-6);
        assert!((gust(&w, 0.5, 1.0, 0.0) - 0.48).abs() < 1e-6);
        assert_eq!(gust(&w, 0.6, 1.0, 1.0), 0.6);
        assert_eq!(gust(&w, 0.3, 1.0, 0.0), 0.3);
    }

    #[test]
    fn a_copy_falls_through_the_ground_to_below_the_lowest_by_its_height() {
        assert!(!fallen(-10.5, -10.0, 1.0));
        assert!(fallen(-11.5, -10.0, 1.0));
    }

    #[test]
    fn a_copy_starts_at_the_top_or_anywhere_in_the_column_to_fill_it() {
        let rain = rain();
        assert_eq!(start_height(&rain, 2.0, false, 0.5), 30.0);
        assert_eq!(start_height(&rain, 2.0, true, 0.5), 16.0);
        assert_eq!(start_height(&rain, 2.0, true, 0.0), 0.0);
    }

    #[test]
    fn a_copy_is_dropped_over_a_block_in_view() {
        let mut weather = Weather {
            kinds: Arc::default(),
            wind: Wind::default(),
            speed: 0.6,
            gusts: false,
            floor: -10.0,
            drift: [0.0; 2],
            falling: None,
            drawn: None,
            seen: 0,
            rng: Random::new(7),
        };
        let seen = [[16.0, 32.0]];
        for _ in 0..50 {
            let (at, fell) = weather.drop(&rain(), 2.0, &seen, 8.0, false).unwrap();
            assert!((16.0..24.0).contains(&at.x) && (32.0..40.0).contains(&at.y));
            assert_eq!(at.z, 30.0);
            let speed = fell.length();
            assert!((35.9..44.1).contains(&speed), "{speed}");
            assert!(fell.angle_between(Vec3::NEG_Z) <= 5f32.to_radians() + 1e-4);
        }
        assert!(weather.drop(&rain(), 2.0, &[], 8.0, false).is_none());
    }

    #[test]
    fn a_copy_turns_only_about_the_y_axis() {
        let t = placed(Vec3::ZERO, Vec3::new(3.0, 5.0, -4.0));
        let down = t.rotation * world(0.0, 0.0, -1.0);
        assert!(down.distance(world(0.6, 0.0, -0.8)) < 1e-5, "{down}");
        let y = t.rotation * world(0.0, 1.0, 0.0);
        assert!(y.distance(world(0.0, 1.0, 0.0)) < 1e-5, "{y}");
    }

    #[test]
    fn a_copy_points_along_its_fall() {
        let fell = Vec3::new(3.0, 0.0, -4.0);
        let t = placed(Vec3::new(1.0, 2.0, 3.0), fell);
        assert!(t.translation.distance(world(1.0, 2.0, 3.0)) < 1e-5);
        let down = t.rotation * world(0.0, 0.0, -1.0);
        assert!(down.distance(world(0.6, 0.0, -0.8)) < 1e-5, "{down}");
    }
}
