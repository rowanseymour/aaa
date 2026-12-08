//! The health each hit has lately taken and each heal given, in the order
//! they came, for what shows damage and heal numbers to read.

use tgdata::Id;

use crate::{LANDINGS_KEPT, Target, World};

/// Health a hit took from a thing, or a heal gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dealt {
    /// Counts from 1, in the order they came, so a reader can tell which
    /// it hasn't seen whenever in a tick it looks: special operations
    /// land between ticks as well as in them.
    pub number: u64,
    pub time: f32,
    pub to: Target,
    /// For a hit, its damage after resistance, even past the health that
    /// was left; for a heal, the health it gave back.
    pub amount: f32,
    /// What dealt it, if a thing did.
    pub by: Option<Target>,
    pub what: Dealing,
}

/// Whether health was taken or given back.
#[derive(Debug, Clone, PartialEq)]
pub enum Dealing {
    Damage {
        /// Its damage type.
        kind: Option<Id>,
        /// It came on top of an attack's main damage.
        additive: bool,
    },
    Heal,
}

impl World {
    /// The hits and heals of the last [`LANDINGS_KEPT`] seconds, oldest
    /// first.
    pub fn dealt(&self) -> &[Dealt] {
        &self.dealt
    }

    /// Notes the health a hit by `by` took from `to`.
    pub(crate) fn note_damage(
        &mut self,
        to: Target,
        amount: f32,
        by: Option<Target>,
        kind: Option<Id>,
        additive: bool,
    ) {
        self.note_dealt(to, amount, by, Dealing::Damage { kind, additive });
    }

    /// Notes the health `by` gave back to `to`.
    pub(crate) fn note_heal(&mut self, to: Target, amount: f32, by: Option<Target>) {
        self.note_dealt(to, amount, by, Dealing::Heal);
    }

    fn note_dealt(&mut self, to: Target, amount: f32, by: Option<Target>, what: Dealing) {
        let number = self.dealt.last().map_or(self.dealt_before, |d| d.number) + 1;
        self.dealt.push(Dealt {
            number,
            time: self.time,
            to,
            amount,
            by,
            what,
        });
    }

    /// Forgets what's too old for anything still to read.
    pub(crate) fn forget_dealt(&mut self) {
        let now = self.time;
        let old = (self.dealt.iter())
            .take_while(|d| d.time + LANDINGS_KEPT <= now)
            .count();
        if let Some(last) = self.dealt[..old].last() {
            self.dealt_before = last.number;
        }
        self.dealt.drain(..old);
    }
}

#[cfg(test)]
mod tests {
    use crate::Target;
    use crate::testing::{at_war, battle, soldier};

    #[test]
    fn what_was_dealt_is_kept_a_few_ticks_and_counted_on_from_there() {
        let mut w = battle(&[1, 2], vec![soldier(vec![])], at_war());
        w.note_heal(Target::Unit(0), 1.0, None);
        w.tick();
        w.note_damage(Target::Unit(0), 2.0, None, None, false);
        for _ in 1..crate::testing::steps_in(crate::LANDINGS_KEPT) {
            w.tick();
        }
        // The first is as old as it's kept for, and the next tick forgets
        // it first.
        w.forget_dealt();
        let kept: Vec<u64> = w.dealt().iter().map(|d| d.number).collect();
        assert_eq!(kept, [2]);
        w.tick();
        w.forget_dealt();
        assert!(w.dealt().is_empty());
        w.note_heal(Target::Unit(0), 1.0, None);
        assert_eq!(w.dealt()[0].number, 3);
    }
}
