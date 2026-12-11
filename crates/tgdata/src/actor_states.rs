//! What the data says of each state things can be in, beyond what other
//! subjects read of them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::{GameData, Id, defs};

/// The ids of `states` that `holds` of, as the first to define each has
/// it.
fn first_where(
    states: &[defs::ActorState],
    holds: impl Fn(&defs::ActorState) -> bool,
) -> HashSet<Id> {
    let mut seen = HashSet::new();
    let mut out = HashSet::new();
    for state in states {
        let Some(id) = &state.ids else { continue };
        if seen.insert(id) && holds(state) {
            out.insert(id.clone());
        }
    }
    out
}

fn busy(states: &[defs::ActorState]) -> HashSet<Id> {
    first_where(states, |s| crate::is(&s.kind, "busy"))
}

fn formationless(states: &[defs::ActorState]) -> HashSet<Id> {
    first_where(states, |s| crate::is(&s.formation_required, "broken"))
}

fn priorities(states: &[defs::ActorState]) -> HashMap<Id, i32> {
    let mut out = HashMap::new();
    for state in states {
        if let Some(id) = &state.ids {
            out.entry(id.clone()).or_insert(state.priority.unwrap_or(0));
        }
    }
    out
}

impl GameData {
    /// Each state's priority, which of a thing's states shows as what it's
    /// doing, as the first to define each has it; 0 where it sets none.
    pub fn state_priorities(&self) -> HashMap<Id, i32> {
        priorities(&self.actor_states())
    }

    /// The states whose type is `busy`, which changes what a building in
    /// one offers.
    pub fn busy_states(&self) -> HashSet<Id> {
        busy(&self.actor_states())
    }

    /// The states a regiment has no formation in, whose
    /// `formation_required` is `BROKEN`, as the first to define each has it.
    pub fn formationless_states(&self) -> HashSet<Id> {
        formationless(&self.actor_states())
    }

    /// Every state the state files define, in the order they load, those
    /// defined twice included.
    pub(crate) fn actor_states(&self) -> Arc<Vec<defs::ActorState>> {
        self.kept("actor_states", || {
            self.read_all(|n| n.starts_with("game/actor_states"), "ActorState")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_states_typed_busy_are_busy_and_the_first_definition_wins() {
        let states: Vec<defs::ActorState> = crate::tests::read_all(
            "[ActorState]\n{\n\tIDS = structure_packing\n\ttype = busy\n}\n\
             [ActorState]\n{\n\tIDS = structure_recruiting\n\ttype = queue\n}\n\
             [ActorState]\n{\n\tIDS = mind_resting\n}\n\
             [ActorState]\n{\n\tIDS = structure_razing\n\ttype = BUSY\n}\n\
             [ActorState]\n{\n\tIDS = structure_packing\n\ttype = none\n}\n",
            "ActorState",
        );
        let mut got: Vec<_> = busy(&states).into_iter().collect();
        got.sort();
        assert_eq!(
            got,
            [Id::from("structure_packing"), Id::from("structure_razing")]
        );
    }

    #[test]
    fn priorities_default_to_nothing_and_the_first_definition_wins() {
        let states: Vec<defs::ActorState> = crate::tests::read_all(
            "[ActorState]\n{\n\tIDS = structure_normal\n}\n\
             [ActorState]\n{\n\tIDS = under_siege\n\tpriority = 12\n}\n\
             [ActorState]\n{\n\tIDS = under_siege\n\tpriority = 2\n}\n",
            "ActorState",
        );
        let got = priorities(&states);
        assert_eq!(got[&Id::from("structure_normal")], 0);
        assert_eq!(got[&Id::from("UNDER_SIEGE")], 12);
    }

    #[test]
    fn states_whose_formation_required_is_broken_have_no_formation() {
        let states: Vec<defs::ActorState> = crate::tests::read_all(
            "[ActorState]\n{\n\tIDS = mind_routing\n\tformation_required = BROKEN\n}\n\
             [ActorState]\n{\n\tIDS = mind_moving\n\tformation_required = DESIRED\n}\n\
             [ActorState]\n{\n\tIDS = mind_razing\n\tformation_required = broken\n}\n\
             [ActorState]\n{\n\tIDS = mind_resting\n}\n",
            "ActorState",
        );
        let mut got: Vec<_> = formationless(&states).into_iter().collect();
        got.sort();
        assert_eq!(got, [Id::from("mind_razing"), Id::from("mind_routing")]);
    }
}
