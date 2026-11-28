//! Flares: what a side places with a team command to ask its allies to
//! attack, defend, build or explore somewhere, or at something.

use serde::{Deserialize, Serialize};
use tgmap::{Id, Outcome, Relation};

use crate::{Notice, Piece, Refused, TICK, World};

/// The orders flares ask for, by the team command that places them.
pub const TEAM_FLARES: [(&str, &str); 4] = [
    ("team_attack", "kill"),
    ("team_defend", "guard"),
    ("team_build", "construct"),
    ("team_explore", "explore"),
];

/// A flare a side has placed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flare {
    /// What tells it from every other flare in the match.
    pub id: u32,
    pub template: Id,
    /// The side that placed it.
    pub owner: u32,
    /// The ally it's for, or none for all of them.
    pub to: Option<u32>,
    /// What it's on, or none for one on a place.
    pub on: Option<Piece>,
    /// Where it was placed; one on a thing is drawn where that is.
    pub at: [f32; 2],
    /// The tick it goes on.
    pub ends: u64,
}

/// What a flare is placed on: a place, or a thing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum FlareAim {
    Place([f32; 2]),
    Thing(Piece),
}

impl World {
    /// The flare template that asks for `order` on what `aimed` is.
    fn flare_template(&self, order: &str, on_thing: bool) -> Option<Id> {
        let mut found: Vec<_> = (self.rules.flares.iter())
            .filter(|(_, f)| f.command.as_str() == order && f.on_thing == on_thing)
            .map(|(id, _)| id.clone())
            .collect();
        // Whichever the data lists, the same on every machine.
        found.sort();
        found.into_iter().next()
    }

    /// Whether `player` may place the flare the team command `command`
    /// places on what `aimed` is, for the ally `to` or all of them: the
    /// template it places.
    pub fn may_flare(
        &self,
        player: u32,
        command: &str,
        to: Option<u32>,
        aimed: FlareAim,
    ) -> Result<Id, Refused> {
        let order = TEAM_FLARES
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, o)| *o)
            .ok_or(Refused::Unable)?;
        if to.is_some_and(|ally| ally == player || !self.is_ally(player, ally)) {
            return Err(Refused::Unable);
        }
        if let FlareAim::Thing(piece) = aimed
            && (!self.piece_exists(piece) || self.left(piece))
        {
            return Err(Refused::InvalidTarget);
        }
        // Explore takes the place under a thing.
        let aimed = match (order, aimed) {
            ("explore", FlareAim::Thing(piece)) => FlareAim::Place(self.middle(piece)),
            _ => aimed,
        };
        if let FlareAim::Thing(piece) = aimed
            && !self.flare_suits(player, order, piece)
        {
            return Err(Refused::InvalidTarget);
        }
        let on_thing = matches!(aimed, FlareAim::Thing(_));
        self.flare_template(order, on_thing).ok_or(Refused::Unable)
    }

    /// Whether `piece` is something a flare for `order` placed by `player`
    /// may be on.
    fn flare_suits(&self, player: u32, order: &str, piece: Piece) -> bool {
        let owner = self.piece_owner(piece);
        let relation = self.sides.relation(player, owner);
        match order {
            "kill" => relation == Relation::Enemy,
            "guard" => owner == player || relation == Relation::Ally,
            "construct" => owner == player || self.sides.player(owner).is_none(),
            _ => false,
        }
    }

    fn is_ally(&self, player: u32, other: u32) -> bool {
        self.sides.player(other).is_some_and(|p| !p.independent)
            && self.sides.relation(player, other) == Relation::Ally
    }

    /// Places the flare `command` places for `player`, taking away its
    /// oldest when it has as many as a side keeps.
    pub(crate) fn place_flare(
        &mut self,
        player: u32,
        command: &str,
        to: Option<u32>,
        aimed: FlareAim,
    ) -> Result<(), Refused> {
        let template = self.may_flare(player, command, to, aimed)?;
        let aimed = match aimed {
            FlareAim::Thing(piece) if !self.rules.flares[&template].on_thing => {
                FlareAim::Place(self.middle(piece))
            }
            _ => aimed,
        };
        let (on, at) = match aimed {
            FlareAim::Place(at) => (None, at),
            FlareAim::Thing(piece) => (Some(piece), self.middle(piece)),
        };
        let most = self.rules.most_flares.max(1);
        while self.flares.iter().filter(|f| f.owner == player).count() >= most {
            let oldest = self.flares.iter().position(|f| f.owner == player);
            oldest.map(|i| self.flares.remove(i));
        }
        let seconds = self.rules.flares[&template].duration;
        let id = self.next_id;
        self.next_id += 1;
        self.flares.push(Flare {
            id,
            template,
            owner: player,
            to,
            on,
            at,
            ends: self.ticks + (seconds / TICK).round() as u64,
        });
        self.notices.push(Notice::Flared { flare: id });
        Ok(())
    }

    /// Whether `player` may take away the flare `id`: only its owner may.
    pub(crate) fn may_cancel_flare(&self, player: u32, id: u32) -> Result<(), Refused> {
        match self.flares.iter().find(|f| f.id == id) {
            Some(f) if f.owner == player => Ok(()),
            Some(_) => Err(Refused::NotYours),
            None => Err(Refused::Unable),
        }
    }

    pub(crate) fn cancel_flare(&mut self, player: u32, id: u32) -> Result<(), Refused> {
        self.may_cancel_flare(player, id)?;
        self.flares.retain(|f| f.id != id);
        Ok(())
    }

    /// The flare `id`, while it's there.
    pub fn flare(&self, id: u32) -> Option<&Flare> {
        self.flares.iter().find(|f| f.id == id)
    }

    /// Where a flare is: on what it's on, or where it was placed.
    pub fn flare_position(&self, flare: &Flare) -> [f32; 2] {
        flare.on.map_or(flare.at, |piece| self.middle(piece))
    }

    /// The sides a flare is for.
    pub fn flare_for(&self, flare: &Flare) -> Vec<u32> {
        match flare.to {
            Some(ally) => vec![ally],
            None => (self.sides.players.iter())
                .map(|p| p.id)
                .filter(|&p| p != flare.owner && self.is_ally(flare.owner, p))
                .collect(),
        }
    }

    /// Whether `player` sees `flare`: its owner and those it's for do,
    /// one on a thing while they see that thing; nobody else ever does.
    pub fn sees_flare(&self, player: u32, flare: &Flare) -> bool {
        if player != flare.owner && !self.flare_for(flare).contains(&player) {
            return false;
        }
        match flare.on {
            None => true,
            Some(Piece::Organization(r)) => {
                (self.organizations[r].units.iter()).any(|&u| self.sees_unit(player, u))
            }
            Some(Piece::Building(b)) => self.sees_building(player, b),
        }
    }

    /// Takes away the flares whose time is up, whose thing has gone or
    /// no longer suits them, and those for a side that's gone.
    pub(crate) fn keep_flares(&mut self) {
        let ticks = self.ticks;
        let keep: Vec<bool> = (self.flares.iter())
            .map(|f| {
                let order = self
                    .rules
                    .flares
                    .get(&f.template)
                    .map(|t| t.command.as_str());
                let thing = f.on.is_none_or(|piece| {
                    !self.left(piece) && order.is_none_or(|o| self.still_suits(f.owner, o, piece))
                });
                let ally = f.to.is_none_or(|ally| !self.side_gone(ally));
                ticks < f.ends && thing && ally && !self.side_gone(f.owner)
            })
            .collect();
        let mut keep = keep.into_iter();
        self.flares.retain(|_| keep.next().unwrap_or(false));
    }

    /// Whether what a flare is on still suits it: an attack flare's thing
    /// is still an enemy's, a defend flare's still its side's or an ally's.
    fn still_suits(&self, player: u32, order: &str, piece: Piece) -> bool {
        match order {
            "kill" | "guard" => self.flare_suits(player, order, piece),
            _ => true,
        }
    }

    fn side_gone(&self, player: u32) -> bool {
        self.fates
            .get(&player)
            .is_some_and(|f| f.resigned || f.outcome == Outcome::Lost)
    }
}

crate::hash::digest!(Flare {
    id,
    template,
    owner,
    to,
    on,
    at,
    ends
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use crate::testing::{at_war, battle, rifle, run, soldier};

    /// Player 1's rifleman, player 2's, its enemy, and player 3's, its
    /// ally, with the game's flare templates.
    fn sides() -> World {
        let fighters = (0..3).map(|_| soldier(vec![rifle(1.0, 1.0)])).collect();
        let mut w = battle(&[1, 2, 3], fighters, at_war());
        let flare = |command: &str, on_thing| tgmap::Flare {
            command: command.into(),
            on_thing,
            duration: 180.0,
            offset: [0.0, 0.0, 7.0],
            all_allies: [1.0; 3],
        };
        for (id, command, on_thing) in [
            ("attack_actor_flare", "kill", true),
            ("attack_location_flare", "kill", false),
            ("defend_actor_flare", "guard", true),
            ("defend_location_flare", "guard", false),
            ("explore_flare", "explore", false),
        ] {
            w.rules.flares.insert(id.into(), flare(command, on_thing));
        }
        w
    }

    fn flare(command: &str, aimed: FlareAim) -> Command {
        Command::Flare {
            command: command.into(),
            to: None,
            aimed,
        }
    }

    fn on(r: usize) -> FlareAim {
        FlareAim::Thing(Piece::Organization(r))
    }

    #[test]
    fn a_flare_on_a_thing_is_only_where_its_order_suits_the_thing() {
        let mut w = sides();
        let refused = |w: &mut World, c| w.apply(1, c).unwrap_err();
        assert_eq!(
            refused(&mut w, flare("team_attack", on(2))),
            Refused::InvalidTarget
        );
        assert_eq!(
            refused(&mut w, flare("team_defend", on(1))),
            Refused::InvalidTarget
        );
        w.apply(1, flare("team_attack", on(1))).unwrap();
        w.apply(1, flare("team_defend", on(2))).unwrap();
        let templates: Vec<_> = w.flares.iter().map(|f| f.template.as_str()).collect();
        assert_eq!(templates, ["attack_actor_flare", "defend_actor_flare"]);
        assert_eq!(w.flares[0].on, Some(Piece::Organization(1)));
    }

    #[test]
    fn explore_takes_the_place_under_a_thing() {
        let mut w = sides();
        w.apply(1, flare("team_explore", on(1))).unwrap();
        let f = &w.flares[0];
        assert_eq!((f.template.as_str(), f.on), ("explore_flare", None));
        assert_eq!(f.at, w.middle(Piece::Organization(1)));
    }

    #[test]
    fn a_flare_on_what_isnt_there_is_refused() {
        let mut w = sides();
        for command in ["team_explore", "team_attack"] {
            let refused = w.apply(1, flare(command, on(99))).unwrap_err();
            assert_eq!(refused, Refused::InvalidTarget);
        }
    }

    #[test]
    fn a_flare_is_for_an_ally_only() {
        let mut w = sides();
        let to = |ally| Command::Flare {
            command: "team_attack".into(),
            to: Some(ally),
            aimed: FlareAim::Place([5.0, 5.0]),
        };
        assert_eq!(w.apply(1, to(2)).unwrap_err(), Refused::Unable);
        assert_eq!(w.apply(1, to(1)).unwrap_err(), Refused::Unable);
        w.apply(1, to(3)).unwrap();
        assert_eq!(w.flare_for(&w.flares[0]), [3]);
    }

    #[test]
    fn a_side_keeps_its_newest_flares_up_to_the_most() {
        let mut w = sides();
        for x in 0..7 {
            let at = FlareAim::Place([x as f32, 1.0]);
            w.apply(1, flare("team_attack", at)).unwrap();
        }
        let kept: Vec<_> = w.flares.iter().map(|f| f.at[0]).collect();
        assert_eq!(kept, [2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(w.notices().len(), 7);
    }

    #[test]
    fn a_flare_goes_when_its_time_is_up() {
        let mut w = sides();
        w.rules
            .flares
            .get_mut(&Id::from("attack_location_flare"))
            .unwrap()
            .duration = 2.0;
        w.apply(1, flare("team_attack", FlareAim::Place([5.0, 5.0])))
            .unwrap();
        run(&mut w, 1.5);
        assert_eq!(w.flares.len(), 1);
        run(&mut w, 1.0);
        assert!(w.flares.is_empty());
    }

    #[test]
    fn a_flare_goes_when_its_thing_no_longer_suits_it() {
        let mut w = sides();
        w.apply(1, flare("team_defend", on(2))).unwrap();
        w.organizations[2].owner = 2;
        run(&mut w, 0.1);
        assert!(w.flares.is_empty());
    }

    #[test]
    fn only_its_owner_and_those_its_for_see_a_flare_and_only_its_owner_cancels_it() {
        let mut w = sides();
        w.apply(1, flare("team_attack", FlareAim::Place([5.0, 5.0])))
            .unwrap();
        let f = w.flares[0].clone();
        assert!(w.sees_flare(1, &f) && w.sees_flare(3, &f));
        assert!(!w.sees_flare(2, &f));
        let cancel = Command::CancelFlare { flare: f.id };
        assert_eq!(w.apply(3, cancel.clone()).unwrap_err(), Refused::NotYours);
        w.apply(1, cancel).unwrap();
        assert!(w.flares.is_empty());
    }
}
