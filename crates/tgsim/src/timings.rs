//! How long a match's ticks take, part by part, for finding what's slow.
//! Measuring changes nothing in the match, so copies timed differently
//! still play out the same.

use std::time::{Duration, Instant};

/// How often something has run, and how long it took.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stat {
    pub count: u64,
    pub total: Duration,
    pub worst: Duration,
}

impl Stat {
    pub fn add(&mut self, took: Duration) {
        self.count += 1;
        self.total += took;
        self.worst = self.worst.max(took);
    }

    pub fn mean(&self) -> Duration {
        match self.count {
            0 => Duration::ZERO,
            n => Duration::from_secs_f64(self.total.as_secs_f64() / n as f64),
        }
    }
}

/// How long a world's ticks have taken since it was made or last
/// [cleared](Timings::clear): whole, each of their parts, and its
/// computer players' thinking about it.
#[derive(Debug, Clone, Default)]
pub struct Timings {
    pub tick: Stat,
    /// Each part of a tick, in the order a tick plays them.
    pub parts: Vec<(&'static str, Stat)>,
    pub thinking: Stat,
    /// Where in `parts` the tick being played has got to.
    next: usize,
}

impl Timings {
    pub fn clear(&mut self) {
        *self = Timings::default();
    }

    /// Takes the part `name` of a tick as having run since `began`.
    pub(crate) fn part(&mut self, name: &'static str, began: Instant) {
        let took = began.elapsed();
        // Parts come in the same order every tick, so the next one is
        // nearly always where the last left off.
        let at = match self.parts.get(self.next) {
            Some((n, _)) if *n == name => self.next,
            _ => match self.parts.iter().position(|(n, _)| *n == name) {
                Some(at) => at,
                None => {
                    self.parts.push((name, Stat::default()));
                    self.parts.len() - 1
                }
            },
        };
        self.parts[at].1.add(took);
        self.next = at + 1;
    }

    /// Takes a whole tick as having run since `began`.
    pub(crate) fn tick(&mut self, began: Instant) {
        self.tick.add(began.elapsed());
        self.next = 0;
    }

    /// Takes the computer players as having thought since `began`.
    pub fn thought(&mut self, began: Instant) {
        self.thinking.add(began.elapsed());
    }
}

/// Plays `world.part(args)`, a part of a tick, timing it.
macro_rules! timed {
    ($world:ident . $part:ident ( $($arg:expr),* )) => {{
        #[cfg(feature = "trace")]
        let _span = tracing::info_span!(stringify!($part)).entered();
        let began = std::time::Instant::now();
        let out = $world.$part($($arg),*);
        $world.timings.part(stringify!($part), began);
        out
    }};
}
pub(crate) use timed;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_keep_their_order_and_add_up_by_name() {
        let mut t = Timings::default();
        for _ in 0..3 {
            let began = Instant::now();
            t.part("move", began);
            t.part("fight", began);
            t.tick(began);
        }
        t.part("fight", Instant::now());
        let names: Vec<_> = t.parts.iter().map(|(n, s)| (*n, s.count)).collect();
        assert_eq!(names, [("move", 3), ("fight", 4)]);
        assert_eq!(t.tick.count, 3);
        assert!(t.tick.worst >= t.tick.mean());
        t.clear();
        assert!(t.parts.is_empty());
    }

    #[test]
    fn a_world_times_its_ticks_without_changing_how_they_play() {
        let mut timed = crate::testing::skirmish();
        let mut cleared = timed.clone();
        for _ in 0..5 {
            timed.tick();
            cleared.tick();
            cleared.timings.clear();
        }
        assert_eq!(timed.hash(), cleared.hash());
        assert_eq!(timed.timings.tick.count, 5);
        let travel = timed.timings.parts.iter().find(|(n, _)| *n == "travel");
        assert_eq!(travel.map(|(_, s)| s.count), Some(5));
    }
}
