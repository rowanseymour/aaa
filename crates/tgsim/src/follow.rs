//! Organizations moved onto something, keeping near it.

use crate::{PURSUIT_REACH, Piece, World, ahead, drifted, heading, within};

/// The share of its reach short of what it's moved onto that an
/// organization makes for: a little inside, so that it's within reach once
/// there despite rounding.
const SHORT: f32 = 0.99;

impl World {
    /// Where the organization at `r` makes for to be near `piece`: its
    /// place round it in its group, or else the thing's own position
    /// ([movement#regiment-onto-thing]), or for a unit on its own, on the
    /// way there, [`PURSUIT_REACH`] of its control range short of it; and
    /// the way it faces there.
    ///
    /// [movement#regiment-onto-thing]: ../../../docs/spec/movement.toml
    pub(crate) fn near(&self, r: usize, piece: Piece) -> ([f32; 2], [f32; 2]) {
        let reach = SHORT * self.reach_of(r);
        let (here, there) = (self.centre(r), self.middle(piece));
        let way = heading(here, there);
        let way = way.unwrap_or(self.organizations[r].facing);
        match (self.in_reach(r, piece), self.group_aim(r)) {
            (true, _) => (here, way),
            (false, Some(aim)) => (aim, way),
            (false, None) if !self.lone(r) => (there, way),
            (false, None) => (ahead(there, way, -reach), way),
        }
    }

    /// How near an organization moved onto something comes to it.
    pub(crate) fn reach_of(&self, r: usize) -> f32 {
        PURSUIT_REACH * self.organizations[r].control(&self.rules.guard_rules)
    }

    /// Whether the organization at `r` is within reach of `piece`, which
    /// it was moved onto. A regiment is by its own position, which trails
    /// its leader, with the thing in its control zone, as an attack has
    /// it ([movement#regiment-onto-thing]); a unit on its own by where it
    /// stands.
    ///
    /// [movement#regiment-onto-thing]: ../../../docs/spec/movement.toml
    fn in_reach(&self, r: usize, piece: Piece) -> bool {
        let reach = self.reach_of(r);
        if self.lone(r) {
            return within(self.centre(r), self.middle(piece), reach);
        }
        let there = match piece {
            Piece::Organization(e) => self.organizations[e].banner.at,
            Piece::Building(b) => self.buildings[b].position,
        };
        within(self.organizations[r].banner.at, there, reach) && self.pursued_in_control(r, piece)
    }

    /// Whether the organization at `r` keeps company with something: moved
    /// onto it, with no fight on, and both still there. What it was moved
    /// onto is forgotten once gone.
    fn company(&mut self, r: usize) -> Option<Piece> {
        let piece = self.organizations[r].task.follow?;
        if self.destroyed(r) {
            return None;
        }
        if self.left(piece) {
            self.organizations[r].task.follow = None;
            return None;
        }
        self.organizations[r].engaged.is_empty().then_some(piece)
    }

    /// Has each unit on its own moved onto something stop once it's near,
    /// done with a building, and on its beat set off again after what's
    /// moved [`PURSUIT_DRIFT`](crate::PURSUIT_DRIFT) off where it was
    /// headed. A regiment sees to it at its [looks](Self::look_at_company).
    pub(crate) fn keep_company(&mut self) {
        for r in 0..self.organizations.len() {
            let Some(piece) = self.company(r).filter(|_| self.lone(r)) else {
                continue;
            };
            let (here, there) = (self.centre(r), self.middle(piece));
            if self.in_reach(r, piece) {
                let organization = &self.organizations[r];
                // It stops as soon as it's near, even short of where it was
                // headed should what it's near have come its way.
                if !within(organization.position, there, self.reach_of(r)) {
                    let facing = organization.facing;
                    self.send(r, here, facing);
                }
                if matches!(piece, Piece::Building(_)) {
                    self.organizations[r].task.follow = None;
                }
                continue;
            }
            if !self.on_beat(r) {
                continue;
            }
            let (to, facing) = self.near(r, piece);
            if drifted(self.sent_to(r), to, here) {
                self.send(r, to, facing);
            }
        }
    }

    /// Has the regiment at `r`, at a look, see to what it was moved onto
    /// before anything else ([movement#regiment-onto-thing]): within
    /// reach it stops where it is, done with a building, its look over
    /// if that stopped a move, which this returns; otherwise it sets off
    /// again after what's
    /// moved [`PURSUIT_DRIFT`](crate::PURSUIT_DRIFT) off where it was
    /// headed. One whose group is timing its arrival carries on to its
    /// place.
    ///
    /// [movement#regiment-onto-thing]: ../../../docs/spec/movement.toml
    pub(crate) fn look_at_company(&mut self, r: usize) -> bool {
        let Some(piece) = self.company(r).filter(|_| !self.lone(r)) else {
            return false;
        };
        if self.in_reach(r, piece) {
            // Its group timing its arrival, it carries on to its place.
            if self.group_aim(r).is_some() && self.organizations[r].taking_part {
                return false;
            }
            // Only a move under way or yet to be planned is stopped: one
            // standing looks on as usual.
            let organization = &mut self.organizations[r];
            let moving = organization.route_end.is_some() || organization.task.pending.is_some();
            organization.task.pending = None;
            if moving {
                let (here, facing) = (self.centre(r), self.organizations[r].facing);
                self.send_now(r, here, facing);
            }
            if matches!(piece, Piece::Building(_)) {
                self.organizations[r].task.follow = None;
            }
            return moving;
        }
        let (to, facing) = self.near(r, piece);
        if drifted(self.sent_to(r), to, self.centre(r)) {
            self.send(r, to, facing);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::*;
    use crate::{Command, Piece, Refused, distance};

    /// Two regiments of player 1's, the second 30 up from the first.
    fn pair() -> crate::World {
        let mut w = battle(
            &[1, 1],
            vec![soldier(Vec::new()), soldier(Vec::new())],
            at_war(),
        );
        w.units[1].position = [10.0, 40.0];
        put_organization(&mut w, 1, [10.0, 40.0]);
        w
    }

    #[test]
    fn moved_onto_a_regiment_it_rests_near_it_and_follows_it_off() {
        let mut w = pair();
        let onto = Command::MoveOnto {
            organization: 0,
            piece: Piece::Organization(1),
        };
        w.apply(1, onto).unwrap();
        run(&mut w, 30.0);
        // It stops within 0.6 of its control range of 18, short of the
        // regiment, and rests there.
        let gap = distance(w.centre(0), w.centre(1));
        assert!(gap <= 10.8 && gap > 5.0, "{gap}");
        assert!(!w.underway(0));
        assert_eq!(w.state(0), Some(tgdata::RESTING));
        assert_eq!(w.organizations[0].task.follow, Some(Piece::Organization(1)));
        let away = Command::Move {
            organization: 1,
            to: [10.0, 75.0],
            facing: None,
        };
        w.apply(1, away).unwrap();
        // It shows as moving as soon as what it's near does, before it
        // sets off itself.
        run_until(&mut w, 2.0, |w| w.units[1].moving());
        assert!(!w.underway(0));
        assert_eq!(w.state(0), None);
        assert_eq!(w.activity(0), "mind_moving");
        run(&mut w, 40.0);
        let gap = distance(w.centre(0), w.centre(1));
        assert!(w.centre(0)[1] > 60.0 && gap <= 10.8, "{gap}");
        assert!(!w.underway(0));
        // A new order ends it.
        let stop = Command::Stop { organization: 0 };
        w.apply(1, stop).unwrap();
        assert_eq!(w.organizations[0].task.follow, None);
    }

    #[test]
    fn a_regiment_heads_for_the_thing_itself_and_is_in_reach_by_its_own_position() {
        let mut w = pair();
        let onto = Command::MoveOnto {
            organization: 0,
            piece: Piece::Organization(1),
        };
        w.apply(1, onto).unwrap();
        w.plan_pending();
        assert_eq!(w.organizations[0].route_end, Some([10.0, 40.0]));
        // Its members beside the other regiment, its own position still
        // trailing out of reach, it isn't there yet.
        w.units[0].position = [10.0, 35.0];
        w.organizations[0].banner.at = [10.0, 29.1];
        assert!(!w.in_reach(0, Piece::Organization(1)));
        // The boundary counts.
        w.organizations[0].banner.at = [10.0, 29.2];
        assert!(w.in_reach(0, Piece::Organization(1)));
        // By the other's own position too, not where its members stand.
        w.organizations[1].banner.at = [10.0, 41.0];
        assert!(!w.in_reach(0, Piece::Organization(1)));
    }

    #[test]
    fn it_stops_as_soon_as_whatever_its_moved_onto_comes_its_way() {
        let mut w = pair();
        let onto = Command::MoveOnto {
            organization: 0,
            piece: Piece::Organization(1),
        };
        order(&mut w, 1, onto);
        let towards = Command::Move {
            organization: 1,
            to: [10.0, 10.0],
            facing: None,
        };
        order(&mut w, 1, towards);
        run(&mut w, 7.0);
        // Within reach well short of where it set off for, it's stopped
        // at its first look after.
        assert!(distance(w.centre(0), w.centre(1)) <= 10.8);
        assert!(w.organizations[0].position[1] < 25.0);
        assert!(!w.underway(0));
    }

    #[test]
    fn moved_onto_a_building_it_stops_short_and_is_done() {
        let w = battle(&[1], vec![soldier(Vec::new())], at_war());
        let mut w = with_buildings(w, &[building(9, 1, [10.0, 50.0])]);
        let onto = Command::MoveOnto {
            organization: 0,
            piece: Piece::Building(0),
        };
        w.apply(1, onto).unwrap();
        run(&mut w, 30.0);
        let gap = distance(w.centre(0), [10.0, 50.0]);
        assert!(gap <= 10.8 && gap > 5.0, "{gap}");
        assert_eq!(w.organizations[0].task.follow, None);
        assert!(w.resting(0));
    }

    #[test]
    fn regiments_moved_onto_one_thing_stop_on_the_side_each_came_from() {
        let w = battle(
            &[1, 1],
            vec![soldier(Vec::new()), soldier(Vec::new())],
            at_war(),
        );
        let mut w = with_buildings(w, &[building(9, 1, [40.0, 40.0])]);
        for (r, at) in [(0, [10.0, 40.0]), (1, [70.0, 40.0])] {
            w.units[r].position = at;
            put_organization(&mut w, r, at);
        }
        for organization in 0..2 {
            let onto = Command::MoveOnto {
                organization,
                piece: Piece::Building(0),
            };
            w.apply(1, onto).unwrap();
        }
        run(&mut w, 30.0);
        let (west, east) = (w.centre(0), w.centre(1));
        assert!(west[0] < 40.0 && east[0] > 40.0, "{west:?} {east:?}");
        for at in [west, east] {
            let gap = distance(at, [40.0, 40.0]);
            assert!(gap <= 10.8 && gap > 5.0, "{gap}");
        }
    }

    #[test]
    fn nothing_moves_onto_itself_or_what_is_gone() {
        let mut w = pair();
        let onto = |piece| Command::MoveOnto {
            organization: 0,
            piece,
        };
        let itself = onto(Piece::Organization(0));
        assert_eq!(w.apply(1, itself), Err(Refused::Unable));
        w.units[1].die(0.0);
        assert_eq!(
            w.apply(1, onto(Piece::Organization(1))),
            Err(Refused::Unable)
        );
    }
}
