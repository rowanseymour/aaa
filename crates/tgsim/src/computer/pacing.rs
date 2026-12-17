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
/// may come.
#[derive(Debug, Default)]
pub struct Gap {
    /// The game time the last of them came at.
    last: Option<f32>,
    /// Those due and held back, by player: the game time each was due at
    /// and the game time it last asked at.
    waiting: BTreeMap<u32, (f32, f32)>,
    /// The game time asked at now, and the one before.
    now: f32,
    before: f32,
}

impl Gap {
    /// Whether `player`'s think, due at game time `due`, may come at `now`:
    /// its first comes at once, short of another of the kind on the same
    /// step, and the rest at least `every` seconds after the last of the
    /// kind, those due soonest first.
    pub fn may(&mut self, player: u32, due: f32, now: f32, first: bool, every: f32) -> bool {
        if now != self.now {
            (self.before, self.now) = (self.now, now);
        }
        if first {
            return self.last != Some(now);
        }
        self.waiting.insert(player, (due, now));
        // One that's stopped asking, being gone or switched off, holds no
        // one back.
        let before = self.before;
        self.waiting.retain(|_, &mut (_, asked)| asked >= before);
        let open = self.last.is_none_or(|last| now >= last + every);
        let soonest =
            (self.waiting.iter()).min_by(|(p, (a, _)), (q, (b, _))| a.total_cmp(b).then(p.cmp(q)));
        open && soonest.is_some_and(|(&p, _)| p == player)
    }

    /// Notes that `player`'s think came on `now`.
    pub fn came(&mut self, player: u32, now: f32) {
        self.last = Some(now);
        self.waiting.remove(&player);
    }
}

/// The thinks of each kind, and the refreshes of every computer player's
/// picture of strength, which come all at once.
#[derive(Debug, Default)]
pub struct Turns {
    pub plans: Gap,
    pub reactions: Gap,
    /// The game time the next refresh is due at, once there's been one.
    next_refresh: Option<f32>,
    refreshes: u64,
}

/// Who a refresh of strength is in [`Turns::plans`], which holds it apart
/// from plans like one of them.
const REFRESH: u32 = u32::MAX;

impl Turns {
    /// How many refreshes of strength there have been by game time `now`:
    /// the first at once, the rest `every` seconds after the one before,
    /// held apart from plans like a plan by `gap`.
    // computer-players#strength-refresh, computer-players#think-gap
    pub fn refreshes(&mut self, now: f32, every: f32, gap: f32) -> u64 {
        match self.next_refresh {
            None => {
                self.next_refresh = Some(now + every);
                self.refreshes += 1;
            }
            Some(due) if now >= due && self.plans.may(REFRESH, due, now, false, gap) => {
                self.plans.came(REFRESH, now);
                self.next_refresh = Some(now + every);
                self.refreshes += 1;
            }
            Some(_) => {}
        }
        self.refreshes
    }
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

    #[test]
    fn waiting_thinks_come_the_gap_apart_soonest_due_first() {
        let mut gap = Gap::default();
        assert!(gap.may(2, 0.0, 0.0, true, 0.0));
        gap.came(2, 0.0);
        // Another first think waits a tick.
        assert!(!gap.may(3, 0.0, 0.0, true, 0.0));
        assert!(gap.may(3, 0.0, 1.0, true, 0.0));
        gap.came(3, 1.0);
        // Both due by tick 5, but 3 sooner; the gap's 10 ticks.
        assert!(!gap.may(2, 5.0, 5.0, false, 10.0));
        assert!(!gap.may(3, 4.0, 5.0, false, 10.0));
        assert!(!gap.may(2, 5.0, 11.0, false, 10.0));
        assert!(gap.may(3, 4.0, 11.0, false, 10.0));
        gap.came(3, 11.0);
        assert!(!gap.may(2, 5.0, 12.0, false, 10.0));
        assert!(gap.may(2, 5.0, 21.0, false, 10.0));
    }

    #[test]
    fn one_that_stops_asking_holds_no_one_back() {
        let mut gap = Gap::default();
        gap.came(1, 0.0);
        assert!(!gap.may(1, 1.0, 5.0, false, 10.0));
        assert!(!gap.may(2, 2.0, 6.0, false, 10.0));
        assert!(gap.may(2, 2.0, 10.0, false, 10.0));
    }

    #[test]
    fn strength_is_refreshed_on_its_own_turns_held_apart_from_plans() {
        let mut turns = Turns::default();
        assert_eq!(turns.refreshes(0.0, 10.0, 2.0), 1);
        // The first doesn't hold the first plans back.
        assert!(turns.plans.may(1, 0.0, 0.0, true, 2.0));
        turns.plans.came(1, 0.0);
        assert_eq!(turns.refreshes(5.0, 10.0, 2.0), 1);
        // Due at 10, but a plan came at 9.
        assert!(turns.plans.may(1, 9.0, 9.0, false, 2.0));
        turns.plans.came(1, 9.0);
        assert_eq!(turns.refreshes(10.0, 10.0, 2.0), 1);
        // A plan due after it waits for it, and the gap after it.
        assert!(!turns.plans.may(1, 10.5, 11.0, false, 2.0));
        assert_eq!(turns.refreshes(11.0, 10.0, 2.0), 2);
        assert!(!turns.plans.may(1, 10.5, 12.0, false, 2.0));
        assert!(turns.plans.may(1, 10.5, 13.0, false, 2.0));
        turns.plans.came(1, 13.0);
        // The next is due 10 seconds after it came.
        assert_eq!(turns.refreshes(20.0, 10.0, 2.0), 2);
        assert_eq!(turns.refreshes(21.0, 10.0, 2.0), 3);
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
