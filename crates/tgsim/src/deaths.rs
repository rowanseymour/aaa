//! The deaths lately, with what was attacking each as it died, which
//! computer players learn from.

use tgdata::Id;

use crate::{SECOND, Target, World};

/// How long a death is kept for computer players to read it.
const KEPT: u64 = 10 * SECOND;

/// A unit's or building's death.
#[derive(Debug, Clone)]
pub struct Death {
    /// Counts deaths from 1, in the order they came.
    pub number: u64,
    /// The tick it died on.
    pub at: u64,
    pub what: Target,
    pub owner: u32,
    /// Its kind: a unit's own template, not its regiment's.
    pub kind: Id,
    /// Its combat value at full health.
    pub value: f32,
    /// The units that had it as their target as it died.
    pub attackers: Vec<usize>,
    /// The sum of their combat values at full health.
    pub attacking: f32,
}

impl World {
    /// The deaths of the last few seconds, oldest first.
    pub fn recent_deaths(&self) -> &[Death] {
        &self.deaths
    }

    /// Notes the death of `what`, just killed.
    pub(crate) fn note_death(&mut self, what: Target) {
        let (owner, kind) = match what {
            Target::Unit(u) => {
                let unit = &self.units[u];
                (
                    self.organizations[unit.organization].owner,
                    unit.template.clone(),
                )
            }
            Target::Building(b) => {
                let building = &self.buildings[b];
                (building.owner, building.template.clone())
            }
        };
        let attackers: Vec<usize> = (0..self.units.len())
            .filter(|&u| self.units[u].alive() && self.units[u].target == Some(what))
            .collect();
        let attacking = attackers.iter().map(|&u| self.unit_value(u)).sum();
        let number = self.deaths.last().map_or(self.deaths_before, |d| d.number) + 1;
        let death = Death {
            number,
            at: self.ticks,
            what,
            owner,
            kind,
            value: self.target_value(what),
            attackers,
            attacking,
        };
        self.deaths.push(death);
    }

    /// Forgets deaths too old for anyone to be still to read.
    pub(crate) fn forget_deaths(&mut self) {
        let now = self.ticks;
        let old = self.deaths.iter().take_while(|d| d.at + KEPT < now).count();
        if let Some(last) = self.deaths[..old].last() {
            self.deaths_before = last.number;
        }
        self.deaths.drain(..old);
    }
}

#[cfg(test)]
mod tests {
    use crate::Target;
    use crate::testing::{at_war, battle, rifle, run_until, soldier};

    #[test]
    fn a_death_names_what_was_attacking_it() {
        let mut w = battle(
            &[1, 2],
            vec![
                soldier(vec![rifle(12.0, 50.0)]),
                soldier(vec![rifle(12.0, 1.0)]),
            ],
            at_war(),
        );
        run_until(&mut w, 30.0, |w| !w.units[1].alive());
        let deaths = w.recent_deaths();
        assert_eq!(deaths.len(), 1);
        let death = &deaths[0];
        assert_eq!(
            (death.number, death.what, death.owner),
            (1, Target::Unit(1), 2)
        );
        assert_eq!(death.attackers, vec![0]);
        // Kept a while for computer players to read, then forgotten.
        run_until(&mut w, 30.0, |w| w.recent_deaths().is_empty());
        assert!(w.recent_deaths().is_empty());
    }
}
