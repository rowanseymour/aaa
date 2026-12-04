//! What a lobby has chosen for each of a map's sides, and how it changes as
//! people and computer players move between them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use tgdata::Id;

/// What's chosen for the sides, by player id. A side is held by a person,
/// left open for nobody, or else played by a computer player.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Slots {
    /// The nation, faction and handicap chosen for each side, where one is.
    pub nations: BTreeMap<u32, Id>,
    pub factions: BTreeMap<u32, Id>,
    pub handicaps: BTreeMap<u32, Id>,
    /// The profile chosen for each side's computer player; one at random
    /// where none is.
    pub computers: BTreeMap<u32, Id>,
    /// The sides nobody holds.
    pub open: BTreeSet<u32>,
    /// The machine each computer player belongs to, by player id, as the
    /// host knows it; whoever runs the host's where none is.
    pub owners: BTreeMap<u32, u32>,
}

impl Slots {
    /// Every one of `sides` left open, with nothing chosen.
    pub fn left_open(sides: &[u32]) -> Slots {
        Slots {
            open: sides.iter().copied().collect(),
            ..Slots::default()
        }
    }

    /// Whether nobody holds side `player`.
    pub fn is_open(&self, player: u32) -> bool {
        self.open.contains(&player)
    }

    /// Puts a computer player on side `player`, playing by profile `sai`
    /// or one at random.
    pub fn computer(&mut self, player: u32, sai: Option<Id>) {
        self.open.remove(&player);
        chosen(&mut self.computers, player, sai);
    }

    /// Leaves side `player` for nobody, with nothing chosen for it.
    pub fn empty(&mut self, player: u32) {
        self.nations.remove(&player);
        self.factions.remove(&player);
        self.handicaps.remove(&player);
        self.computers.remove(&player);
        self.owners.remove(&player);
        self.open.insert(player);
    }

    /// Has the people on sides `a` and `b` trade places, each taking their
    /// nation and faction along; anything else stays with the side.
    pub fn trade(&mut self, a: u32, b: u32) {
        swap(&mut self.nations, a, b);
        swap(&mut self.factions, a, b);
    }

    /// Has whatever plays sides `a` and `b` trade places, taking all that's
    /// chosen for it along, or leaving its old side open if the other was.
    pub fn exchange(&mut self, a: u32, b: u32) {
        swap(&mut self.nations, a, b);
        swap(&mut self.factions, a, b);
        swap(&mut self.handicaps, a, b);
        swap(&mut self.computers, a, b);
        swap(&mut self.owners, a, b);
        let (open_a, open_b) = (self.open.remove(&a), self.open.remove(&b));
        if open_b {
            self.open.insert(a);
        }
        if open_a {
            self.open.insert(b);
        }
    }

    /// Moves a person from side `from` to side `to`, none being to watch.
    /// Their nation and faction go with them. A computer player on `to`
    /// trades places with them, taking its profile, handicap, nation,
    /// faction and machine to `from`, or goes where they come from no side; a side
    /// they leave with nobody coming to it is left open.
    pub fn seat(&mut self, from: Option<u32>, to: Option<u32>) {
        if from == to {
            return;
        }
        let computer = to.filter(|&t| !self.is_open(t));
        fn took<V>(map: &mut BTreeMap<u32, V>, side: Option<u32>) -> Option<V> {
            side.and_then(|s| map.remove(&s))
        }
        let mine = (
            took(&mut self.nations, from),
            took(&mut self.factions, from),
        );
        let theirs = (took(&mut self.nations, to), took(&mut self.factions, to));
        let sai = took(&mut self.computers, computer);
        let handicap = took(&mut self.handicaps, to);
        let owner = took(&mut self.owners, to);
        if let Some(to) = to {
            self.open.remove(&to);
            put(&mut self.nations, to, mine.0);
            put(&mut self.factions, to, mine.1);
        }
        let Some(from) = from else {
            return;
        };
        if computer.is_none() {
            self.empty(from);
            return;
        }
        put(&mut self.nations, from, theirs.0);
        put(&mut self.factions, from, theirs.1);
        put(&mut self.computers, from, sai);
        put(&mut self.handicaps, from, handicap);
        put(&mut self.owners, from, owner);
    }
}

/// Sets `map`'s entry for `player` to `id`, or clears it with none.
pub(crate) fn chosen(map: &mut BTreeMap<u32, Id>, player: u32, id: Option<Id>) {
    match id {
        Some(id) => _ = map.insert(player, id),
        None => _ = map.remove(&player),
    }
}

/// Sets `map`'s entry for `player` to `value` where there's one.
fn put<V>(map: &mut BTreeMap<u32, V>, player: u32, value: Option<V>) {
    if let Some(value) = value {
        map.insert(player, value);
    }
}

/// Has `map`'s entries for `a` and `b` trade places.
fn swap<V>(map: &mut BTreeMap<u32, V>, a: u32, b: u32) {
    let (on_a, on_b) = (map.remove(&a), map.remove(&b));
    put(map, a, on_b);
    put(map, b, on_a);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Id {
        Id::from(s)
    }

    /// A person on side 1 as the USA, and Konev's computer player on side
    /// 2 as Russia on Easy.
    fn slots() -> Slots {
        Slots {
            nations: [(1, id("usa")), (2, id("rus"))].into(),
            factions: [(1, id("patton")), (2, id("konev"))].into(),
            handicaps: [(2, id("easy"))].into(),
            computers: [(2, id("konev_sai"))].into(),
            open: BTreeSet::from([3]),
            owners: [(2, 7)].into(),
        }
    }

    #[test]
    fn moving_onto_a_computer_players_side_trades_places_with_it() {
        let mut slots = slots();
        slots.seat(Some(1), Some(2));
        assert_eq!(slots.nations, [(1, id("rus")), (2, id("usa"))].into());
        assert_eq!(slots.factions, [(1, id("konev")), (2, id("patton"))].into());
        assert_eq!(slots.handicaps, [(1, id("easy"))].into());
        assert_eq!(slots.computers, [(1, id("konev_sai"))].into());
        assert_eq!(slots.owners, [(1, 7)].into());
        assert_eq!(slots.open, BTreeSet::from([3]));
    }

    #[test]
    fn moving_onto_an_open_side_leaves_the_old_one_open() {
        let mut slots = slots();
        slots.seat(Some(1), Some(3));
        assert_eq!(slots.nations, [(2, id("rus")), (3, id("usa"))].into());
        assert_eq!(slots.open, BTreeSet::from([1]));
        // And to watch, open too.
        slots.seat(Some(3), None);
        assert_eq!(slots.open, BTreeSet::from([1, 3]));
        assert_eq!(slots.nations, [(2, id("rus"))].into());
    }

    #[test]
    fn coming_from_no_side_puts_out_the_computer_player() {
        let mut slots = slots();
        slots.seat(None, Some(2));
        assert!(slots.computers.is_empty() && slots.handicaps.is_empty());
        assert!(slots.owners.is_empty());
        assert_eq!(slots.nations, [(1, id("usa"))].into());
    }

    #[test]
    fn people_trading_places_take_their_nations_and_factions() {
        let mut slots = slots();
        slots.nations.remove(&2);
        slots.trade(1, 2);
        assert_eq!(slots.nations, [(2, id("usa"))].into());
        assert_eq!(slots.factions, [(1, id("konev")), (2, id("patton"))].into());
        assert_eq!(slots.handicaps, [(2, id("easy"))].into());
    }

    #[test]
    fn computer_players_move_with_all_that_is_chosen_for_them() {
        let mut slots = slots();
        slots.exchange(2, 3);
        assert_eq!(slots.nations, [(1, id("usa")), (3, id("rus"))].into());
        assert_eq!(slots.factions, [(1, id("patton")), (3, id("konev"))].into());
        assert_eq!(slots.handicaps, [(3, id("easy"))].into());
        assert_eq!(slots.computers, [(3, id("konev_sai"))].into());
        assert_eq!(slots.owners, [(3, 7)].into());
        assert_eq!(slots.open, BTreeSet::from([2]));
        slots.computer(2, Some(id("rommel_sai")));
        slots.exchange(2, 3);
        assert_eq!(
            slots.computers,
            [(2, id("konev_sai")), (3, id("rommel_sai"))].into()
        );
        assert!(slots.open.is_empty());
    }

    #[test]
    fn a_computer_player_on_an_open_side_takes_it() {
        let mut slots = slots();
        slots.computer(3, Some(id("chuikov_sai")));
        assert!(slots.open.is_empty());
        slots.empty(2);
        assert_eq!(slots.open, BTreeSet::from([2]));
        assert!(!slots.nations.contains_key(&2) && !slots.computers.contains_key(&2));
    }
}
