//! How long a match's frames and ticks take, for finding what's slow.

use std::fmt::Write;
use std::time::Duration;

use bevy::prelude::*;
use tgsim::timings::{Stat, Timings};

use crate::orders::Orders;
use crate::{Screen, Sim};

/// How many of the slowest parts of a tick a report lists.
const SLOWEST: usize = 10;

/// How long the match's frames have taken, and how many ticks each played:
/// a frame playing more than one is the sim catching up, after a tick
/// took longer than a tick's time.
#[derive(Resource, Default)]
pub(crate) struct Frames {
    time: Stat,
    /// Frames that played no tick, one, two, and three or more.
    ticks: [u64; 4],
    most: u64,
    /// The steps the match had played at the end of the last frame.
    seen: Option<u64>,
}

impl Frames {
    fn clear(&mut self) {
        *self = Frames {
            seen: self.seen,
            ..default()
        };
    }
}

pub(crate) struct Perf;

impl Plugin for Perf {
    fn build(&self, app: &mut App) {
        app.init_resource::<Frames>()
            .add_systems(Last, count.run_if(in_state(Screen::Match)))
            .add_systems(OnExit(Screen::Match), |mut frames: ResMut<Frames>| {
                *frames = Frames::default()
            });
    }
}

fn count(mut frames: ResMut<Frames>, real: Res<Time<Real>>, sim: Res<Sim>) {
    let steps = sim.0.steps;
    if let Some(seen) = frames.seen.replace(steps) {
        let played = steps.saturating_sub(seen);
        frames.time.add(real.delta());
        frames.ticks[played.min(3) as usize] += 1;
        frames.most = frames.most.max(played);
    }
}

/// Starts what's kept over.
pub(crate) fn clear(world: &mut World) {
    world.resource_mut::<Sim>().0.timings.clear();
    if let Some(mut orders) = world.get_resource_mut::<Orders>()
        && let Some(host) = orders.host_timings()
    {
        host.clear();
    }
    if let Some(mut frames) = world.get_resource_mut::<Frames>() {
        frames.clear();
    }
}

/// Says how long frames and ticks have taken since the match began or
/// what's kept was cleared.
pub(crate) fn report(world: &mut World) -> String {
    let mut out = String::new();
    if let Some(f) = world.get_resource::<Frames>() {
        let [none, one, two, more] = f.ticks;
        _ = writeln!(
            out,
            "frames: {}, {}; ticks a frame: none {none}, 1 {one}, 2 {two}, 3+ {more} (most {})",
            f.time.count,
            took(&f.time),
            f.most
        );
    }
    copy(&mut out, "game's copy", &world.resource::<Sim>().0.timings);
    let host = (world.get_resource_mut::<Orders>())
        .and_then(|mut o| o.host_timings().map(|t| t.clone()));
    if let Some(host) = host {
        copy(&mut out, "host's copy", &host);
    }
    out.pop();
    out
}

fn copy(out: &mut String, name: &str, t: &Timings) {
    _ = write!(out, "{name}: {} ticks, {}", t.tick.count, took(&t.tick));
    // Computer players think in whichever copy runs them, which is the
    // host's where there's one here.
    if !t.thinking.total.is_zero() {
        _ = write!(out, "; computer players {}", took(&t.thinking));
    }
    out.push('\n');
    let mut parts: Vec<_> = t.parts.iter().collect();
    parts.sort_by_key(|(_, s)| std::cmp::Reverse(s.total));
    let whole = t.tick.total.as_secs_f64().max(f64::MIN_POSITIVE);
    for (part, s) in parts.into_iter().take(SLOWEST) {
        let share = 100.0 * s.total.as_secs_f64() / whole;
        _ = writeln!(out, "  {part}: {}, {share:.0}%", took(s));
    }
}

fn took(s: &Stat) -> String {
    format!("mean {} ms, worst {} ms", ms(s.mean()), ms(s.worst))
}

fn ms(d: Duration) -> String {
    format!("{:.2}", d.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_count_the_ticks_each_played() {
        let mut app = App::new();
        let world = crate::orders::testing::with_hq(1);
        app.insert_resource(Sim(world))
            .init_resource::<Time<Real>>()
            .init_resource::<Frames>()
            .add_systems(Update, count);
        app.update();
        app.update();
        for _ in 0..3 {
            app.world_mut().resource_mut::<Sim>().0.tick();
        }
        app.update();
        let frames = app.world().resource::<Frames>();
        assert_eq!(frames.ticks, [1, 0, 0, 1]);
        assert_eq!(frames.most, 3);
    }

    #[test]
    fn a_report_lists_the_slowest_parts_of_a_tick() {
        let mut world = World::new();
        let mut sim = crate::orders::testing::with_hq(1);
        sim.tick();
        world.insert_resource(Sim(sim));
        world.init_resource::<Frames>();
        let said = report(&mut world);
        let lines: Vec<_> = said.lines().collect();
        assert!(lines[0].starts_with("frames: 0,"), "{said}");
        assert!(lines[1].starts_with("game's copy: 1 ticks,"), "{said}");
        assert_eq!(lines.len(), 2 + SLOWEST, "{said}");
        clear(&mut world);
        assert!(report(&mut world).contains("game's copy: 0 ticks"));
    }
}
