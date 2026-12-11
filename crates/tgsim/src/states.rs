//! The states a building is in, by the data's ids, and which of a thing's
//! states weighs most.

use std::cmp::Reverse;

use tgdata::Id;

use crate::{State, Work, World};

pub const STRUCTURE_NORMAL: &str = "structure_normal";
pub const STRUCTURE_PACKING: &str = "structure_packing";
pub const STRUCTURE_UNPACKING: &str = "structure_unpacking";
pub const STRUCTURE_RESEARCHING: &str = "structure_researching";
pub const STRUCTURE_RECRUITING: &str = "structure_recruiting";
pub const UNDER_SIEGE: &str = "under_siege";
pub const CONSTRUCTION: &str = "construction";
pub const OUT_OF_SUPPLY: &str = "out_of_supply";
pub const RESTING: &str = "mind_resting";
pub const DISABLED: &str = "disabled";
pub const DEAD: &str = "dead";

impl World {
    /// The one structure state the building at `b` is in: packing or
    /// unpacking, researching or recruiting while its queue's front item
    /// is under way, and otherwise normal.
    pub fn structure_state(&self, b: usize) -> &'static str {
        let building = &self.buildings[b];
        match building.queue.front().map(|c| &c.work) {
            _ if building.packing.is_some() => STRUCTURE_PACKING,
            _ if building.unpacking.is_some() => STRUCTURE_UNPACKING,
            Some(Work::Research(_)) => STRUCTURE_RESEARCHING,
            Some(Work::Raise(_)) => STRUCTURE_RECRUITING,
            None => STRUCTURE_NORMAL,
        }
    }

    /// Every state the building at `b` is in. One that's left the map is
    /// in none but dead, and that only if it was destroyed; one standing is
    /// in its structure state, and any of under siege, under construction,
    /// out of supply, disabled, and resting for one that packs up as a
    /// regiment does.
    pub fn building_states(&self, b: usize) -> Vec<Id> {
        let building = &self.buildings[b];
        if building.gone() {
            let dead = matches!(building.state, State::Destroyed(_));
            return dead.then(|| Id::from(DEAD)).into_iter().collect();
        }
        let also = [
            (UNDER_SIEGE, building.besieged.is_some()),
            (CONSTRUCTION, building.constructing),
            (OUT_OF_SUPPLY, self.out_of_supply(b)),
            (RESTING, self.rules.packing.contains_key(&building.template)),
            (DISABLED, building.state == State::Disabled),
        ];
        let also = also.into_iter().filter_map(|(s, on)| on.then_some(s));
        (std::iter::once(self.structure_state(b)).chain(also))
            .map(Id::from)
            .collect()
    }

    /// Of `states`, the one that shows as what their thing is doing: the
    /// highest priority, and on a tie the one the game numbers first.
    pub fn weightiest<'a>(&self, states: &'a [Id]) -> Option<&'a Id> {
        let priority = |s: &Id| self.rules.state_priorities.get(s).copied().unwrap_or(0);
        let number = |s: &Id| crate::triggers::state_number(s.as_str()).unwrap_or(usize::MAX);
        (states.iter()).max_by_key(|s| (priority(s), Reverse(number(s))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world with one building standing, at index 0.
    fn standing() -> World {
        crate::testing::siege(&[crate::testing::building(1, 1, [20.0, 20.0])])
    }

    fn priorities(w: &mut World) {
        w.rules.state_priorities = [
            (STRUCTURE_PACKING, 14),
            (UNDER_SIEGE, 12),
            (CONSTRUCTION, 10),
            (STRUCTURE_RESEARCHING, 8),
            (OUT_OF_SUPPLY, 6),
            (RESTING, 4),
            (DISABLED, 4),
        ]
        .into_iter()
        .map(|(s, p)| (Id::from(s), p))
        .collect();
    }

    fn top(w: &World, b: usize) -> String {
        let states = w.building_states(b);
        w.weightiest(&states).unwrap().to_string()
    }

    #[test]
    fn a_standing_building_is_in_one_structure_state_and_what_else_holds() {
        let mut w = standing();
        let b = 0;
        assert_eq!(w.building_states(b), [Id::from(STRUCTURE_NORMAL)]);
        w.buildings[b].besieged = Some(0.0);
        w.buildings[b].constructing = true;
        w.buildings[b].state = State::Disabled;
        assert_eq!(
            w.building_states(b),
            [STRUCTURE_NORMAL, UNDER_SIEGE, CONSTRUCTION, DISABLED].map(Id::from)
        );
    }

    #[test]
    fn a_building_gone_is_only_dead_and_only_if_destroyed() {
        let mut w = standing();
        let b = 0;
        w.buildings[b].besieged = Some(0.0);
        w.buildings[b].state = State::Sold(0.0);
        assert!(w.building_states(b).is_empty());
        w.buildings[b].state = State::Destroyed(0.0);
        assert_eq!(w.building_states(b), [Id::from(DEAD)]);
    }

    #[test]
    fn the_highest_priority_shows_and_the_lower_number_wins_a_tie() {
        let mut w = standing();
        priorities(&mut w);
        let b = 0;
        assert_eq!(top(&w, b), STRUCTURE_NORMAL);
        w.buildings[b].state = State::Disabled;
        assert_eq!(top(&w, b), DISABLED);
        let template = w.buildings[b].template.clone();
        w.rules.packing.insert(template, crate::testing::packs());
        assert_eq!(
            top(&w, b),
            RESTING,
            "ties with disabled, and is numbered first"
        );
        w.buildings[b].constructing = true;
        assert_eq!(top(&w, b), CONSTRUCTION);
        w.buildings[b].besieged = Some(0.0);
        assert_eq!(top(&w, b), UNDER_SIEGE);
        w.buildings[b].packing = Some((0.0, 1.0));
        assert_eq!(top(&w, b), STRUCTURE_PACKING);
    }
}
