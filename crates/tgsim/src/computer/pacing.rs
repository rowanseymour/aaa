//! How the computer players one machine runs share its time: their
//! thinks held apart in game time, so they don't all think on one frame,
//! and each think's orders sent out over real time.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::ComputerPlayer;
use crate::{Command, World};

/// The orders one think gives, and how they're spaced out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Batch {
    pub orders: Vec<Command>,
    /// Seconds of real time before the first goes.
    pub wait: f32,
    /// Seconds of real time each waits after the one before, at most,
    /// and all of them together.
    pub step: f32,
    pub most: f32,
}

impl Batch {
    /// `orders`, all to go at once.
    pub fn at_once(orders: Vec<Command>) -> Batch {
        Batch {
            orders,
            ..Batch::default()
        }
    }

    /// Seconds of real time after the think the `k`th of its orders goes.
    fn after(&self, k: usize) -> f32 {
        let n = self.orders.len().max(1) as f32;
        self.wait + k as f32 * self.step.min(self.most / n)
    }
}

/// When the thinks of one kind, of all the computer players on a machine,
/// come (computer-players#think-gap):
/// each player's next is put on one schedule, which holds them apart.
#[derive(Debug, Default)]
pub struct Gap {
    /// The game time the last of them came at.
    last: Option<f32>,
    /// Each player's next, by player: the game time it comes at and the
    /// game time the player last asked at.
    next: BTreeMap<u32, (f32, f32)>,
    /// The game time asked at now, and the one before.
    now: f32,
    before: f32,
}

impl Gap {
    /// Whether `player`'s think may come at `now`: its first comes at once,
    /// short of another of the kind on the same step, and the rest when
    /// the schedule says. One not on the schedule, having missed a step,
    /// is put back on it at `due`, as it is, so that a player thinking
    /// alone keeps its own schedule.
    pub fn may(&mut self, player: u32, due: f32, now: f32, first: bool) -> bool {
        if now != self.now {
            (self.before, self.now) = (self.now, now);
        }
        // One that's stopped asking, being gone or switched off, holds no
        // one back.
        let before = self.before;
        self.next.retain(|_, &mut (_, asked)| asked >= before);
        if first {
            return self.last != Some(now);
        }
        let (at, asked) = self.next.entry(player).or_insert((due, now));
        *asked = now;
        now >= *at
    }

    /// Notes that `player`'s think came at `now`, and puts its next on the
    /// schedule at `next`, every think of the kind at least `every` seconds
    /// apart.
    pub fn came(&mut self, player: u32, now: f32, next: f32, every: f32) {
        self.last = Some(now);
        self.put(player, next, now, every);
    }

    /// Brings `player`'s next think as soon as the schedule allows, unless
    /// it comes by then already.
    pub fn hurry(&mut self, player: u32, now: f32, every: f32) {
        if !self
            .next
            .get(&player)
            .is_some_and(|&(at, _)| at <= now + every)
        {
            self.put(player, now, now, every);
        }
    }

    /// Puts `player`'s next at `at`, then holds every think waiting at
    /// least `every` seconds after `now` and after the one before it.
    fn put(&mut self, player: u32, at: f32, now: f32, every: f32) {
        self.next.insert(player, (at, now));
        let mut order: Vec<(f32, u32)> = (self.next.iter()).map(|(&p, &(at, _))| (at, p)).collect();
        order.sort_by(|(a, p), (b, q)| a.total_cmp(b).then(p.cmp(q)));
        let mut soonest = now + every;
        for (at, p) in order {
            let at = at.max(soonest);
            if let Some(next) = self.next.get_mut(&p) {
                next.0 = at;
            }
            soonest = at + every;
        }
    }
}

/// The thinks of each kind.
#[derive(Debug, Default)]
pub struct Turns {
    pub plans: Gap,
    pub reactions: Gap,
}

/// An order waiting to go.
#[derive(Debug)]
struct Waiting {
    at: Instant,
    player: u32,
    command: Command,
}

/// The computer players' time on one machine.
#[derive(Debug, Default)]
pub struct Pacing {
    turns: Turns,
    /// In the order they were given.
    waiting: Vec<Waiting>,
}

impl Pacing {
    /// Has `computer` think for side `player` about `world`, at `now` in
    /// real time, its orders waiting to go.
    pub fn think(
        &mut self,
        computer: &mut dyn ComputerPlayer,
        world: &World,
        player: u32,
        now: Instant,
    ) {
        // Not before the first tick, so the map's opening triggers (which
        // can switch it off) have run.
        if world.steps == 0 {
            return;
        }
        for batch in computer.think(world, player, &mut self.turns) {
            for k in 0..batch.orders.len() {
                let after = Duration::from_secs_f32(batch.after(k).max(0.0));
                self.waiting.push(Waiting {
                    at: now + after,
                    player,
                    command: batch.orders[k].clone(),
                });
            }
        }
    }

    /// The orders whose time has come by `now`, soonest first, each with
    /// the side it's for.
    pub fn due(&mut self, now: Instant) -> Vec<(u32, Command)> {
        let (mut due, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition::<Vec<_>, _>(|w| w.at <= now);
        self.waiting = waiting;
        due.sort_by_key(|w| w.at);
        due.into_iter().map(|w| (w.player, w.command)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving(organization: usize) -> Command {
        Command::Move {
            organization,
            to: [0.0, 0.0],
            facing: None,
        }
    }

    #[test]
    fn a_batch_spreads_its_orders_by_the_step_or_less_if_they_would_take_too_long() {
        let batch = |n: usize| Batch {
            orders: (0..n).map(moving).collect(),
            wait: 1.0,
            step: 0.05,
            most: 5.0,
        };
        assert_eq!(batch(10).after(0), 1.0);
        assert!((batch(10).after(3) - 1.15).abs() < 1e-6);
        assert!((batch(200).after(100) - 3.5).abs() < 1e-6);
    }

    /// When `player`'s next think comes on `gap`'s schedule.
    fn at(gap: &Gap, player: u32) -> f32 {
        gap.next[&player].0
    }

    #[test]
    fn firsts_come_a_step_apart_then_each_put_holds_the_rest_the_gap_apart() {
        let mut gap = Gap::default();
        assert!(gap.may(1, 0.0, 0.0, true));
        gap.came(1, 0.0, 30.0, 2.0);
        assert!(!gap.may(2, 0.0, 0.0, true));
        assert!(gap.may(2, 0.0, 1.0, true));
        // Both next at 30: the second is held the gap after the first.
        gap.came(2, 1.0, 30.0, 2.0);
        assert_eq!((at(&gap, 1), at(&gap, 2)), (30.0, 32.0));
        assert!(gap.may(1, 30.0, 30.0, false));
        assert!(!gap.may(2, 30.0, 30.0, false));
        gap.came(1, 30.0, 60.0, 2.0);
        assert!(!gap.may(2, 30.0, 31.0, false));
        assert!(gap.may(2, 30.0, 32.0, false));
    }

    #[test]
    fn a_hurried_think_comes_the_gap_after_pushing_back_those_behind() {
        let mut gap = Gap::default();
        gap.came(1, 0.0, 11.0, 2.0);
        gap.came(2, 0.0, 13.0, 2.0);
        gap.came(3, 0.0, 50.0, 2.0);
        gap.hurry(3, 10.0, 2.0);
        assert_eq!((at(&gap, 3), at(&gap, 1), at(&gap, 2)), (12.0, 14.0, 16.0));
        // One whose think comes by then anyway is left as it is.
        gap.hurry(1, 12.0, 2.0);
        assert_eq!((at(&gap, 3), at(&gap, 1), at(&gap, 2)), (12.0, 14.0, 16.0));
    }

    #[test]
    fn one_that_stops_asking_holds_no_one_back() {
        let mut gap = Gap::default();
        gap.came(1, 0.0, 5.0, 10.0);
        gap.came(2, 0.0, 6.0, 10.0);
        assert_eq!((at(&gap, 2), at(&gap, 1)), (10.0, 20.0));
        // 1 asks no more, so is off the schedule a step later.
        assert!(!gap.may(2, 6.0, 6.0, false));
        assert!(!gap.may(2, 6.0, 7.0, false));
        gap.came(3, 7.0, 8.0, 10.0);
        assert_eq!((at(&gap, 3), at(&gap, 2)), (17.0, 27.0));
        // Back, it's put on at its own time.
        assert!(gap.may(1, 9.0, 9.0, false));
    }

    #[test]
    fn orders_go_once_their_time_comes_soonest_first() {
        let start = Instant::now();
        let mut pacing = Pacing::default();
        let batch = |orders| Batch {
            orders,
            wait: 0.0,
            step: 1.0,
            most: 10.0,
        };
        let mut push = |batch: Batch, player, at: Instant| {
            for k in 0..batch.orders.len() {
                let after = Duration::from_secs_f32(batch.after(k));
                let command = batch.orders[k].clone();
                pacing.waiting.push(Waiting {
                    at: at + after,
                    player,
                    command,
                });
            }
        };
        push(batch(vec![moving(0), moving(1), moving(2)]), 1, start);
        let half = Duration::from_millis(500);
        push(batch(vec![moving(10), moving(11)]), 2, start + half);
        assert_eq!(pacing.due(start), [(1, moving(0))]);
        let later = start + Duration::from_millis(1600);
        assert_eq!(
            pacing.due(later),
            [(2, moving(10)), (1, moving(1)), (2, moving(11))]
        );
        assert_eq!(pacing.due(later), []);
        assert_eq!(pacing.due(start + Duration::from_secs(3)), [(1, moving(2))]);
    }

    /// Orders one move whenever it's asked to think.
    struct Eager;

    impl ComputerPlayer for Eager {
        fn think(&mut self, _: &World, _: u32, _: &mut Turns) -> Vec<Batch> {
            vec![Batch::at_once(vec![moving(0)])]
        }
    }

    #[test]
    fn none_thinks_before_the_first_tick() {
        let now = Instant::now();
        let mut pacing = Pacing::default();
        let mut world = crate::testing::skirmish();
        world.steps = 0;
        pacing.think(&mut Eager, &world, 2, now);
        assert_eq!(pacing.due(now), []);
        world.steps = 1;
        pacing.think(&mut Eager, &world, 2, now);
        assert_eq!(pacing.due(now), [(2, moving(0))]);
    }
}
