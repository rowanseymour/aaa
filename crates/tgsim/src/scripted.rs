//! Orders the map's triggers give things, as a player's orders would be
//! given, and the computer control they switch off and on.

use std::collections::BTreeSet;

use tgdata::CommandId;

use crate::targets::Thing;
use crate::{Command, Piece, Shelled, Target, World};

/// What a trigger's order is carried out on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Aim {
    At([f32; 2]),
    On(Thing),
}

/// A command a trigger gives, by the id it names it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptCommand {
    Move,
    Kill,
    Guard,
    Bombard,
    Unpack,
    AirAttack,
}

impl ScriptCommand {
    /// The command with the id `id`, if it's one triggers give.
    pub(crate) fn parse(id: &CommandId) -> Option<Self> {
        match id {
            CommandId::Move => Some(Self::Move),
            CommandId::Kill => Some(Self::Kill),
            CommandId::Guard => Some(Self::Guard),
            CommandId::Bombard => Some(Self::Bombard),
            CommandId::Unpack => Some(Self::Unpack),
            CommandId::AirAttack => Some(Self::AirAttack),
            _ => None,
        }
    }

    fn id(self) -> CommandId {
        match self {
            Self::Move => CommandId::Move,
            Self::Kill => CommandId::Kill,
            Self::Guard => CommandId::Guard,
            Self::Bombard => CommandId::Bombard,
            Self::Unpack => CommandId::Unpack,
            Self::AirAttack => CommandId::AirAttack,
        }
    }
}

/// Who takes a trigger's order given to a thing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Taker {
    /// A regiment, or a lone unit's own organization, by index into
    /// [`World::organizations`].
    Organization(usize),
    /// A regiment's member, by index into [`World::units`], which takes
    /// the order itself, its regiment not ordered.
    Member(usize),
}

/// What the map's triggers have switched computer control off for.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ComputerControl {
    /// Sides whose computer player is to plan and order nothing, by player
    /// id.
    pub(crate) off_for_sides: BTreeSet<u32>,
    /// Things a side's computer player is to leave alone, by their ids.
    pub(crate) off_for_things: BTreeSet<u32>,
}

crate::hash::digest!(ComputerControl {
    off_for_sides,
    off_for_things
});

/// The way a building unpacked by a trigger's order faces, the order
/// carrying no facing of its own.
const UNPACK_FACING: [f32; 2] = [0.0, -1.0];

/// What `actors_lock` has locked, by their ids: regiments, and each of
/// their units apart.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Locks {
    pub(crate) things: BTreeSet<u32>,
}

crate::hash::digest!(Locks { things });

impl World {
    /// [`World::order_by_trigger`] for the command with the id `id`, which
    /// `t` refuses, once unlocked, if it's none triggers give.
    pub(crate) fn order_named_by_trigger(&mut self, t: Thing, id: &str, aim: Aim) -> bool {
        match ScriptCommand::parse(&CommandId::from(id)) {
            Some(command) => self.order_by_trigger(t, command, aim),
            None => {
                self.unlock(t);
                log::debug!("{t:?} takes no {id} order from triggers");
                false
            }
        }
    }

    /// Orders `t` to carry out `command` on what `aim` names, unlocking it
    /// first. Whether it took the order: what doesn't offer the command
    /// refuses it and carries on.
    pub(crate) fn order_by_trigger(&mut self, t: Thing, command: ScriptCommand, aim: Aim) -> bool {
        self.unlock(t);
        // Air Attack is an airfield's, a building's, command.
        if let (Thing::Building(b), ScriptCommand::AirAttack) = (t, command) {
            return self.air_attack_by_trigger(b, aim);
        }
        let organization = match self.taker(t) {
            Some(Taker::Organization(r)) => r,
            // The truck that leads a regiment unpacks with it.
            Some(Taker::Member(u))
                if command == ScriptCommand::Unpack && self.leads_unpacking(u) =>
            {
                self.units[u].organization
            }
            // A member of a regiment that takes no orders takes none alone.
            Some(Taker::Member(u)) => {
                if self.may_steer(self.units[u].organization).is_err() {
                    log::debug!("{t:?} refused {} {aim:?} from triggers", command.id());
                    return false;
                }
                return self.order_member(u, command, aim, 0.0);
            }
            None => {
                log::debug!("{t:?} takes no {} order from triggers", command.id());
                return false;
            }
        };
        // A trigger's order is checked as one, and leaves a regiment in
        // its group.
        self.triggers.ordering = true;
        let player = self.organizations[organization].owner;
        let given = match self.trigger_command(organization, command, aim) {
            // What can't bombard the place it's told to kill at goes there.
            Some(Command::Bombard {
                target: Shelled::Place(to),
                ..
            }) if command == ScriptCommand::Kill => {
                let bombard = Command::Bombard {
                    organization,
                    target: Shelled::Place(to),
                };
                let to = Command::Move {
                    organization,
                    to,
                    facing: None,
                };
                (self.give_order(player, bombard, true))
                    .or_else(|_| self.give_order(player, to, true))
            }
            Some(order) => self.give_order(player, order, true),
            None => Err(crate::Refused::Unable),
        };
        self.triggers.ordering = false;
        match given {
            Ok(()) => true,
            Err(e) => {
                log::debug!("{t:?} refused {} from triggers: {e:?}", command.id());
                false
            }
        }
    }

    /// Has the airfield at `b` send an air attack on or at what `aim`
    /// names, as its owner's order. Whether it took it.
    fn air_attack_by_trigger(&mut self, b: usize, aim: Aim) -> bool {
        let (at, on) = match aim {
            Aim::At(at) => (at, None),
            Aim::On(Thing::Building(target)) => (
                self.buildings[target].position,
                Some(Piece::Building(target)),
            ),
            Aim::On(Thing::Prop(_)) => return false,
            // A unit is aimed at as its regiment.
            Aim::On(t) => match self.regiment_of(t) {
                Some(r) => (self.centre(r), Some(Piece::Organization(r))),
                None => return false,
            },
        };
        let player = self.buildings[b].owner;
        let attack = Command::AirAttack {
            base: crate::Target::Building(b),
            at,
            on,
        };
        self.triggers.ordering = true;
        let given = self.give_order(player, attack, true);
        self.triggers.ordering = false;
        match given {
            Ok(()) => true,
            Err(e) => {
                log::debug!("building {b} refused air_attack from triggers: {e:?}");
                false
            }
        }
    }

    /// Orders `t` to move to `to` at `pace`, a share of its top speed
    /// then, or at top speed for 0. Whether it took the order.
    pub(crate) fn move_by_trigger(&mut self, t: Thing, to: [f32; 2], pace: f32) -> bool {
        if let Some(Taker::Member(u)) = self.taker(t) {
            self.unlock(t);
            return self.order_member(u, ScriptCommand::Move, Aim::At(to), pace);
        }
        if !self.order_by_trigger(t, ScriptCommand::Move, Aim::At(to)) {
            return false;
        }
        if let Some(Taker::Organization(r)) = self.taker(t)
            && pace > 0.0
            && pace < 1.0
        {
            let speed = pace * self.unhurried_speed(r);
            self.organizations[r].task.ordered_speed = Some(speed);
        }
        true
    }

    /// Orders every thing of `player`'s on `things` that can move to `to`.
    /// A member of a regiment that's on `things` too moves as a regiment,
    /// the regiment's move replacing its own.
    pub(crate) fn move_all_by_trigger(&mut self, player: u32, things: &[Thing], to: [f32; 2]) {
        let theirs: Vec<Thing> = (things.iter().copied())
            .filter(|&t| self.thing_owner(t) == Some(player))
            .collect();
        let regiments: BTreeSet<usize> = (theirs.iter())
            .filter_map(|&t| match self.taker(t) {
                Some(Taker::Organization(r)) => Some(r),
                _ => None,
            })
            .collect();
        let mut ordered = BTreeSet::new();
        for t in theirs {
            match self.taker(t) {
                Some(Taker::Organization(r)) if ordered.insert(r) => {
                    self.move_by_trigger(t, to, 0.0);
                }
                Some(Taker::Member(u)) if !regiments.contains(&self.units[u].organization) => {
                    self.move_by_trigger(t, to, 0.0);
                }
                _ => self.unlock(t),
            }
        }
    }

    /// Who takes an order to `t`: a regiment, a lone unit's own
    /// organization, or a regiment's member itself.
    fn taker(&self, t: Thing) -> Option<Taker> {
        let (r, member) = match t {
            Thing::Organization(r) => (r, None),
            Thing::Unit(u) => (self.units[u].organization, Some(u)),
            Thing::Building(_) | Thing::Prop(_) => return None,
        };
        if self.destroyed(r) {
            return None;
        }
        match member.filter(|_| !self.lone(r)) {
            Some(u) => self.units[u].alive().then_some(Taker::Member(u)),
            None => Some(Taker::Organization(r)),
        }
    }

    /// Has the regiment's member at `u` carry out the command with the id
    /// `command` on what `aim` names itself, at `pace` of its top speed,
    /// all of it for 0. Whether it took the order: it takes a move, an
    /// attack or a bombard on its own, out of formation, and no other.
    fn order_member(&mut self, u: usize, command: ScriptCommand, aim: Aim, pace: f32) -> bool {
        // A routing or Exhausted regiment's members take nothing.
        if self.may_steer(self.units[u].organization).is_err() {
            return false;
        }
        let shelled = |t: Thing| match t {
            Thing::Organization(r) => Some(Shelled::Thing(Piece::Organization(r))),
            Thing::Unit(v) => Some(Shelled::Unit(v)),
            Thing::Building(b) => Some(Shelled::Thing(Piece::Building(b))),
            Thing::Prop(_) => None,
        };
        let bombards = self.can_bombard(u);
        match (command, aim) {
            (ScriptCommand::Move, Aim::At(to)) => self.send_astray(u, to, pace),
            (ScriptCommand::Move, Aim::On(t)) => self.send_astray(u, self.thing_at(t), pace),
            (ScriptCommand::Bombard, Aim::At(at)) => self.bombard_alone(u, Shelled::Place(at)),
            (ScriptCommand::Bombard, Aim::On(t)) => {
                shelled(t).is_some_and(|s| self.bombard_alone(u, s))
            }
            // What can bombard bombards; anything else just goes there.
            (ScriptCommand::Kill, Aim::At(at)) => {
                bombards && self.bombard_alone(u, Shelled::Place(at))
                    || self.send_astray(u, at, 0.0)
            }
            // What can bombard never attacks: refused the bombard, it
            // moves onto the thing.
            (ScriptCommand::Kill, Aim::On(t)) if bombards => {
                shelled(t).is_some_and(|s| self.bombard_alone(u, s))
                    || self.send_astray(u, self.thing_at(t), 0.0)
            }
            (ScriptCommand::Kill, Aim::On(t)) => {
                let attacked = match t {
                    Thing::Organization(_) => self.fight_alone(u),
                    Thing::Unit(v) => self.attack_alone(u, Target::Unit(v)),
                    Thing::Building(b) => self.attack_alone(u, Target::Building(b)),
                    Thing::Prop(_) => false,
                };
                // What it can't attack it moves onto instead.
                attacked || self.send_astray(u, self.thing_at(t), 0.0)
            }
            _ => {
                log::debug!(
                    "unit {u} in a regiment takes no {} order from triggers",
                    command.id()
                );
                false
            }
        }
    }

    /// Whether the unit at `u` is the truck its regiment unpacks from.
    fn leads_unpacking(&self, u: usize) -> bool {
        let organization = &self.organizations[self.units[u].organization];
        let primary = organization.primary.and_then(|p| organization.units.get(p));
        organization.unpacks.is_some() && primary == Some(&u)
    }

    /// Where `t` stands.
    fn thing_at(&self, t: Thing) -> [f32; 2] {
        match t {
            Thing::Organization(r) => self.centre(r),
            Thing::Unit(v) => self.units[v].position,
            Thing::Building(b) => self.buildings[b].position,
            Thing::Prop(p) => self.props[p].position,
        }
    }

    /// The player's command that `command` on `aim` is, for `organization`.
    fn trigger_command(
        &self,
        organization: usize,
        command: ScriptCommand,
        aim: Aim,
    ) -> Option<Command> {
        Some(match (command, aim) {
            (ScriptCommand::Move, Aim::At(to)) => Command::Move {
                organization,
                to,
                facing: None,
            },
            (ScriptCommand::Move, Aim::On(t)) => Command::MoveOnto {
                organization,
                piece: self.piece_of(t)?,
            },
            // A plain move there, but for what shells instead of attacking.
            (ScriptCommand::Kill, Aim::At(to)) => match self.shells_instead(organization) {
                true => Command::Bombard {
                    organization,
                    target: Shelled::Place(to),
                },
                false => Command::Move {
                    organization,
                    to,
                    facing: None,
                },
            },
            // As a player's Attack on it: after an enemy, and onto anything
            // else.
            (ScriptCommand::Kill, Aim::On(t)) => {
                // A plain map thing is just gone to.
                let Some(piece) = self.piece_of(t) else {
                    return Some(Command::Move {
                        organization,
                        to: self.thing_at(t),
                        facing: None,
                    });
                };
                // A unit is the target itself, not its regiment.
                let unit = match t {
                    Thing::Unit(u) => Some(u),
                    _ => None,
                };
                let pursue = Command::Pursue {
                    organization,
                    enemy: piece,
                    unit,
                };
                match self.check(self.organizations[organization].owner, &pursue) {
                    Ok(()) => pursue,
                    Err(_) => Command::MoveOnto {
                        organization,
                        piece,
                    },
                }
            }
            (ScriptCommand::Guard, Aim::At(to)) => Command::Guard {
                organization,
                to,
                facing: None,
            },
            (ScriptCommand::Guard, Aim::On(t)) => Command::GuardPiece {
                organization,
                piece: self.piece_of(t)?,
            },
            (ScriptCommand::Bombard, Aim::At(at)) => Command::Bombard {
                organization,
                target: Shelled::Place(at),
            },
            (ScriptCommand::Bombard, Aim::On(t)) => Command::Bombard {
                organization,
                target: Shelled::Thing(self.piece_of(t)?),
            },
            (ScriptCommand::Unpack, Aim::At(at)) => Command::Unpack {
                organization,
                at,
                facing: UNPACK_FACING,
            },
            _ => return None,
        })
    }

    /// Stops every thing in the world and locks it, regiments with their
    /// units.
    pub(crate) fn lock_all(&mut self) {
        let standing: Vec<usize> = (self.remaining_organizations())
            .filter(|&r| self.organization_on_map(r))
            .collect();
        for r in standing {
            self.stop_by_trigger(r);
            self.triggers.locks.things.insert(self.organizations[r].id);
            for &u in &self.organizations[r].units {
                if self.units[u].alive() {
                    self.triggers.locks.things.insert(self.units[u].id);
                }
            }
        }
        let buildings = (self.buildings.iter()).filter(|b| !b.gone()).map(|b| b.id);
        self.triggers.locks.things.extend(buildings);
    }

    /// Has the unit at `u` play `animation` for a trigger, for `length`
    /// seconds or its look's own animation's: one on the move stands where
    /// he is till his next look, and he's locked till it ends
    /// ([triggers](../../../docs/spec/triggers.toml#actor-performs-animation)).
    pub(crate) fn perform(&mut self, u: usize, animation: &tgdata::Id, length: f32) {
        let set = self.animations_in(u, self.units[u].stance.as_ref());
        let length = set
            .and_then(|s| s.lengths.get(animation))
            .map_or(length, |&l| l);
        let now = self.time;
        let unit = &mut self.units[u];
        unit.take_due_stance(now);
        let ends = now + length.max(0.0);
        (unit.playing, unit.performing) = (ends, Some(ends));
        if unit.moving() {
            (unit.speed, unit.set_off) = (0.0, false);
            unit.course.wait = unit.course.wait.max(unit.look);
        }
        self.triggers.locks.things.insert(self.units[u].id);
    }

    /// Unlocks each unit whose trigger's animation has played to its end.
    pub(crate) fn end_performances(&mut self) {
        let now = self.time;
        for unit in &mut self.units {
            if unit.performing.is_some_and(|ends| now >= ends) {
                unit.performing = None;
                self.triggers.locks.things.remove(&unit.id);
            }
        }
    }

    /// Unlocks `t`, and a regiment's units with it.
    fn unlock(&mut self, t: Thing) {
        let id = self.thing_id(t);
        self.triggers.locks.things.remove(&id);
        if let Thing::Organization(r) = t {
            for &u in &self.organizations[r].units {
                self.triggers.locks.things.remove(&self.units[u].id);
            }
        }
    }

    /// Whether the thing with this id is locked, holding back its queued
    /// orders and its units' answer to being hit.
    pub fn locked(&self, id: u32) -> bool {
        self.triggers.locks.things.contains(&id)
    }

    /// Switches computer control of `player`'s side off or back on. Off,
    /// every organization of the side is told to stop, whoever plays it.
    pub(crate) fn set_side_computer_control(&mut self, player: u32, on: bool) {
        let off = &mut self.triggers.computer.off_for_sides;
        match on {
            true => {
                off.remove(&player);
            }
            false => {
                off.insert(player);
                let theirs: Vec<usize> = (self.remaining_organizations())
                    .filter(|&r| self.organizations[r].owner == player)
                    .collect();
                for r in theirs {
                    self.stop_by_trigger(r);
                }
            }
        }
    }

    /// Switches computer control of `t` off, telling it to stop, or back on.
    pub(crate) fn set_thing_computer_control(&mut self, t: Thing, on: bool) {
        let id = self.thing_id(t);
        let off = &mut self.triggers.computer.off_for_things;
        match on {
            true => {
                off.remove(&id);
            }
            false => {
                off.insert(id);
                match self.taker(t) {
                    Some(Taker::Organization(r)) => self.stop_by_trigger(r),
                    // The computer player orders only regiments, so goes on
                    // using its regiment.
                    Some(Taker::Member(u)) => self.stop_member(u),
                    None => {}
                }
            }
        }
    }

    /// Whether a computer player playing `player` may plan and give orders.
    pub fn computer_may_play(&self, player: u32) -> bool {
        !self.triggers.computer.off_for_sides.contains(&player)
    }

    /// Whether a computer player may give orders to the organization at
    /// this index into [`World::organizations`].
    pub fn computer_may_order(&self, organization: usize) -> bool {
        let r = &self.organizations[organization];
        let off = &self.triggers.computer.off_for_things;
        // A lone unit can be named by its own id.
        let lone = match &r.units[..] {
            [u] if self.lone(organization) => off.contains(&self.units[*u].id),
            _ => false,
        };
        self.computer_may_play(r.owner) && !off.contains(&r.id) && !lone
    }

    /// Whether a computer player may use the building at this index into
    /// [`World::buildings`].
    pub fn computer_may_use(&self, building: usize) -> bool {
        let b = &self.buildings[building];
        let off = &self.triggers.computer.off_for_things;
        self.computer_may_play(b.owner) && !off.contains(&b.id)
    }

    /// Has the regiment's member at `u` drop any order of its own and
    /// stand, turned at once to its regiment's facing; one outside its
    /// regiment's zone heads back.
    fn stop_member(&mut self, u: usize) {
        let facing = self.regiment_facing(self.units[u].organization);
        let unit = &mut self.units[u];
        (unit.astray, unit.target, unit.facing) = (None, None, facing);
        self.end_errand(u);
    }

    pub(crate) fn stop_by_trigger(&mut self, organization: usize) {
        let player = self.organizations[organization].owner;
        let stop = Command::Stop { organization };
        self.triggers.ordering = true;
        let given = self.give_order(player, stop, false);
        self.triggers.ordering = false;
        if let Err(e) = given {
            log::debug!("organization {organization} wouldn't stop for triggers: {e:?}");
        }
    }

    /// The id `t` has in the map, or was given as it was made.
    pub(crate) fn thing_id(&self, t: Thing) -> u32 {
        match t {
            Thing::Organization(r) => self.organizations[r].id,
            Thing::Unit(u) => self.units[u].id,
            Thing::Building(b) => self.buildings[b].id,
            Thing::Prop(p) => self.props[p].id,
        }
    }
}

#[cfg(test)]
mod tests {
    use tgmap::{Domain, Pathing};

    use super::{Aim, ScriptCommand};
    use crate::astray::Errand;
    use crate::targets::Thing;
    use crate::testing::*;
    use crate::{Order, TICK, World, distance};

    /// Player 7's squad of two soldiers at 9,10 and 11,10, the first
    /// leading, with a control zone 6 across.
    fn squad() -> World {
        let mut w = world(Pathing::uniform(40, Domain::Land));
        w.organizations[0].control_range = 6.0;
        w
    }

    /// Whether the unit at `u` is within reach of where it was sent.
    fn got_to(w: &World, u: usize, at: [f32; 2]) -> bool {
        distance(w.units[u].position, at) <= crate::ARRIVAL_REACH
    }

    #[test]
    fn a_member_ordered_alone_sets_off_on_its_own_and_stays_inside_its_regiments_zone() {
        let mut w = squad();
        let to = [11.0, 14.0];
        assert!(w.move_by_trigger(Thing::Unit(1), to, 0.0));
        // Its regiment isn't ordered.
        assert_eq!(w.organizations[0].position, [10.0, 10.0]);
        run(&mut w, 10.0);
        assert!(got_to(&w, 1, to));
        assert!(near(w.units[0].position, [9.0, 10.0]));
        // Nothing pulls it back while it's in the zone.
        run(&mut w, 10.0);
        assert!(got_to(&w, 1, to));
    }

    #[test]
    fn a_member_out_of_its_regiments_zone_goes_back_after_a_while() {
        let mut w = squad();
        assert!(w.move_by_trigger(Thing::Unit(1), [11.0, 35.0], 0.0));
        let mut inside = w.time;
        while w.units[1].astray.is_some() {
            assert!(w.time < 30.0, "never went back");
            if w.with_regiment(1) {
                inside = w.time;
            }
            w.tick();
        }
        assert_eq!(w.units[1].errand, Some(Errand::Rejoin));
        // Judged once a second, it's been away from the last look that
        // found it with its regiment for the time, so a second less of it
        // outside at most.
        let seconds = w.time - inside;
        let reattach = w.rules.reattach_seconds;
        assert!(
            seconds > reattach - 1.0 && seconds <= reattach + 2.0 * TICK,
            "{seconds}"
        );
        assert!(w.units[1].position[1] < 35.0);
        run(&mut w, 20.0);
        assert!(got_to(&w, 1, [11.0, 10.0]));
    }

    #[test]
    fn a_member_outside_its_regiments_zone_keeps_on_for_a_place_inside_it() {
        let place = [11.0, 12.0];
        let away = |w: &mut World| {
            w.units[1].position = [11.0, 34.0];
            assert!(w.move_by_trigger(Thing::Unit(1), place, 0.0));
        };
        let mut w = squad();
        away(&mut w);
        run(&mut w, 20.0);
        assert!(got_to(&w, 1, place));
        assert!(w.units[1].astray.is_some());
        // Not for a regiment that's running.
        let mut w = squad();
        away(&mut w);
        w.organizations[0].order = Order::Run;
        run(&mut w, 3.0);
        assert!(w.units[1].astray.is_none());
    }

    #[test]
    fn a_regiments_own_move_replaces_its_members() {
        let mut w = squad();
        assert!(w.move_by_trigger(Thing::Unit(1), [11.0, 14.0], 0.0));
        run(&mut w, 1.0);
        order(
            &mut w,
            7,
            crate::Command::Move {
                organization: 0,
                to: [20.0, 10.0],
                facing: None,
            },
        );
        assert!(w.units[1].astray.is_none());
        run(&mut w, 20.0);
        // Facing east, the leader at the regiment's position and the other
        // 1 to its right.
        assert!(distance(w.centre(0), [20.0, 9.5]) < 0.1);
    }

    #[test]
    fn a_member_ordered_alone_takes_only_a_move() {
        let mut w = squad();
        assert!(!w.order_by_trigger(Thing::Unit(1), ScriptCommand::Guard, Aim::At([20.0, 10.0])));
        assert!(w.units[1].astray.is_none());
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Move, Aim::On(Thing::Unit(0))));
        assert!(w.units[1].astray.is_some());
    }

    #[test]
    fn a_member_of_a_regiment_taking_no_orders_takes_none_alone() {
        let mut w = squad();
        w.organizations[0].mind = crate::Mind::Exhausted;
        let to = Aim::At([11.0, 14.0]);
        assert!(!w.order_by_trigger(Thing::Unit(1), ScriptCommand::Move, to));
        assert!(!w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, to));
        assert!(w.units[1].astray.is_none());
    }

    /// Player 1's rifleman at 10,10 and player 2's pair of them at 2,35
    /// and 30,35, out of its range.
    fn odds() -> World {
        let rifleman = |id, at| {
            let mut m = member(id, at, 2.0);
            m.fighter = Some(soldier(vec![rifle(5.0, 10.0)]));
            m
        };
        let mut one = organization(1, "squad", 1, rifleman(2, [10.0, 10.0]));
        let mut two = organization(3, "squad", 2, rifleman(4, [2.0, 35.0]));
        two.members.push(rifleman(5, [30.0, 35.0]));
        two.formations[0].offsets = vec![[-14.0, 0.0], [14.0, 0.0]];
        for o in [&mut one, &mut two] {
            (o.operational_range, o.control_range) = (Some(34.0), Some(18.0));
        }
        let pathing = Pathing::uniform(40, Domain::Land);
        World::from_organizations(at_war(), pathing, &[one, two])
    }

    #[test]
    fn killing_a_unit_goes_after_that_unit_not_its_regiment() {
        let mut w = odds();
        assert!(w.order_by_trigger(
            Thing::Organization(0),
            ScriptCommand::Kill,
            Aim::On(Thing::Unit(2))
        ));
        assert_eq!(
            w.organizations[0].order,
            Order::Pursue(crate::Piece::Organization(1))
        );
        assert_eq!(w.organizations[0].task.quarry, Some(2));
        w.plan_pending();
        assert!(near(w.organizations[0].position, [30.0, 35.0]));
        // Once it's gone the attack is over, though its regiment isn't.
        let tick = w.time;
        w.units[2].die(tick);
        w.tick();
        assert_eq!(w.organizations[0].order, Order::Move);
        assert!(!w.destroyed(1));
        // Named as a regiment, it's after the whole of it.
        let mut w = odds();
        assert!(w.order_by_trigger(
            Thing::Organization(0),
            ScriptCommand::Kill,
            Aim::On(Thing::Organization(1))
        ));
        assert_eq!(w.organizations[0].task.quarry, None);
        w.plan_pending();
        assert!(near(w.organizations[0].position, [16.0, 35.0]));
    }

    #[test]
    fn killing_what_no_weapon_can_target_moves_onto_it() {
        let mut w = odds();
        for u in &mut w.units {
            let weapons = &mut u.fighter_mut().weapons;
            weapons[0].targets.required = vec![tgdata::Id::from("vehicle")];
        }
        assert!(w.order_by_trigger(
            Thing::Organization(0),
            ScriptCommand::Kill,
            Aim::On(Thing::Unit(2))
        ));
        assert_eq!(w.organizations[0].order, Order::Move);
        assert!(w.organizations[0].task.follow.is_some());
    }

    /// Player 1's pair of men with `weapons` at 9,10 and 11,10, the first
    /// leading, with a control zone 6 across, and player 2's unarmed pair
    /// at 5,30 and 25,30.
    fn sortie(weapons: Vec<tgdata::Weapon>) -> World {
        let man = |id, at, weapons| {
            let mut m = member(id, at, 2.0);
            m.fighter = Some(soldier(weapons));
            m
        };
        let mut ours = organization(1, "squad", 1, man(2, [9.0, 10.0], weapons.clone()));
        ours.members.push(man(3, [11.0, 10.0], weapons));
        ours.formations[0].offsets = vec![[-1.0, 0.0], [1.0, 0.0]];
        let mut theirs = organization(4, "squad", 2, man(5, [5.0, 30.0], vec![]));
        theirs.members.push(man(6, [25.0, 30.0], vec![]));
        theirs.formations[0].offsets = vec![[-10.0, 0.0], [10.0, 0.0]];
        for o in [&mut ours, &mut theirs] {
            (o.operational_range, o.control_range) = (Some(34.0), Some(3.0));
        }
        let pathing = Pathing::uniform(40, Domain::Land);
        let mut w = World::from_organizations(at_war(), pathing, &[ours, theirs]);
        w.rules.engage_reaction = 0.0;
        w
    }

    #[test]
    fn a_member_ordered_to_kill_a_unit_goes_after_it_alone_however_far() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        let kill = |w: &mut World| {
            w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3)))
        };
        assert!(kill(&mut w));
        run_until(&mut w, 30.0, |w| !w.units[3].alive());
        // That very unit, not the rest of its regiment, and its own
        // regiment didn't come.
        assert!(w.units[2].alive());
        assert!(near(w.units[0].position, [9.0, 10.0]));
        assert!(distance(w.units[1].position, [9.0, 10.0]) > 10.0);
        // Done with it, far from its regiment, it goes back, stands once
        // inside the zone, and its resting regiment then sends it to its
        // place at its next look.
        run(&mut w, 1.0);
        assert_eq!(w.units[1].errand, Some(Errand::Rejoin));
        run_until(&mut w, 30.0, |w| w.units[1].errand.is_none());
        assert!(w.with_regiment(1));
        assert!(!near(w.units[1].position, [11.0, 10.0]));
        run(&mut w, 2.0 + 2.0 * TICK);
        assert_eq!(w.units[1].course.goal, Some([11.0, 10.0]));
        run(&mut w, 10.0);
        let at = w.units[1].position;
        assert!(distance(at, [11.0, 10.0]) < 0.01, "{at:?}");
    }

    #[test]
    fn a_member_ordered_alone_gives_up_on_a_target_it_has_no_way_to() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        // A wall right across the map between them.
        for x in 0..w.pathing.side as i32 {
            w.pathing.set_blocked(tgmap::Tile::new(x, 10));
        }
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        run(&mut w, 5.0);
        assert!(!matches!(w.units[1].errand, Some(Errand::Attack(_))));
        assert!(w.units[1].target.is_none() || !w.units[1].moving());
        assert!(w.units[3].alive());
    }

    #[test]
    fn a_member_switched_off_stops_and_its_regiment_stays_the_computers() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        w.tick();
        w.set_thing_computer_control(Thing::Unit(1), false);
        let unit = &w.units[1];
        assert!(unit.errand.is_none() && unit.target.is_none() && !unit.moving());
        assert_eq!(unit.facing, w.regiment_facing(0));
        assert!(w.computer_may_order(0));
        // Taken far off first, it heads back.
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        w.units[1].position = [11.0, 30.0];
        w.set_thing_computer_control(Thing::Unit(1), false);
        assert_eq!(w.units[1].errand, Some(Errand::Rejoin));
    }

    #[test]
    fn a_member_ordered_to_kill_joins_its_regiments_fight() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        w.organizations[0]
            .engaged
            .push(crate::Piece::Organization(1));
        run(&mut w, 1.0);
        assert_eq!(w.units[1].errand, None);
    }

    #[test]
    fn a_regiments_next_order_replaces_its_members_own() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        run(&mut w, 2.0);
        order(&mut w, 1, crate::Command::Stop { organization: 0 });
        assert_eq!(w.units[1].errand, None);
        run(&mut w, 20.0);
        assert!(w.units[3].alive());
        assert!(distance(w.units[1].position, [11.0, 10.0]) <= crate::ARRIVAL_REACH);
    }

    #[test]
    fn a_member_ordered_to_kill_a_regiment_fights_as_if_its_regiment_were_engaged() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        assert!(w.order_by_trigger(
            Thing::Unit(1),
            ScriptCommand::Kill,
            Aim::On(Thing::Organization(1))
        ));
        assert_eq!(w.units[1].errand, Some(Errand::Fight));
        run(&mut w, 1.0);
        // Its regiment isn't engaged, but it picks a target within range.
        assert!(w.organizations[0].engaged.is_empty());
        assert!(w.units[1].target.is_some());
        assert!(w.units[0].target.is_none());
        // Beyond its regiment's range it has nothing to pick.
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        w.organizations[0].operational_range = 5.0;
        assert!(w.order_by_trigger(
            Thing::Unit(1),
            ScriptCommand::Kill,
            Aim::On(Thing::Organization(1))
        ));
        run(&mut w, 2.0);
        assert!(w.units[1].target.is_none());
        assert!(near(w.units[1].position, [11.0, 10.0]));
    }

    #[test]
    fn a_member_ordered_to_kill_what_it_cant_attack_moves_onto_it() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(0))));
        assert!(w.units[1].errand.is_none() && w.units[1].astray.is_some());
        // Unarmed, it moves onto an enemy too.
        let mut w = sortie(vec![]);
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        assert!(w.units[1].astray.is_some());
        // And at a place it just goes there.
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::At([20.0, 10.0])));
        assert!(w.units[1].astray.is_some_and(|a| a.to == [20.0, 10.0]));
    }

    #[test]
    fn a_member_ordered_to_bombard_shells_alone_however_its_regiment_fights() {
        let mut w = sortie(vec![mortar(8.0)]);
        // Without a bombarding weapon it refuses.
        let mut unarmed = sortie(vec![]);
        assert!(!unarmed.order_by_trigger(
            Thing::Unit(1),
            ScriptCommand::Bombard,
            Aim::At([11.0, 30.0])
        ));
        // `kill` is a bombard for what can bombard.
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        assert!(matches!(w.units[1].errand, Some(Errand::Bombard(_))));
        assert!(w.order_by_trigger(
            Thing::Unit(1),
            ScriptCommand::Bombard,
            Aim::At([11.0, 30.0])
        ));
        w.organizations[0]
            .engaged
            .push(crate::Piece::Organization(1));
        run_until(&mut w, 20.0, |w| w.units[1].shot.is_some());
        assert!(matches!(w.units[1].errand, Some(Errand::Bombard(_))));
        // It drove into reach and stopped there.
        assert!(distance(w.units[1].position, [11.0, 30.0]) < 8.0);
        assert!(!w.units[1].moving());
        // At a place it never stops by itself.
        w.organizations[0].engaged.clear();
        run(&mut w, 10.0);
        assert!(w.units[1].errand.is_some());
    }

    #[test]
    fn a_member_of_an_exhausted_or_routing_regiment_takes_no_order() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        w.organizations[0].mind = crate::Mind::Exhausted;
        let to = Aim::At([20.0, 10.0]);
        assert!(!w.order_by_trigger(Thing::Unit(1), ScriptCommand::Move, to));
        assert!(!w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3))));
        assert!(w.units[1].astray.is_none() && w.units[1].errand.is_none());
        w.organizations[0].mind = crate::Mind::Steady;
        assert!(w.order_by_trigger(Thing::Unit(1), ScriptCommand::Move, to));
    }

    #[test]
    fn a_member_that_can_bombard_never_attacks_when_ordered_to_kill() {
        // Out of its mortar's reach and unable to close, it's refused the
        // bombard, and though its rifle reaches it doesn't attack.
        let mut w = sortie(vec![mortar(8.0), rifle(30.0, 25.0)]);
        w.units[1].speed_max = 0.0;
        w.order_by_trigger(Thing::Unit(1), ScriptCommand::Kill, Aim::On(Thing::Unit(3)));
        assert!(w.units[1].errand.is_none());
        run(&mut w, 1.0);
        assert!(w.units[1].target.is_none());
    }

    #[test]
    fn a_member_bombarding_a_unit_stops_when_it_dies() {
        let mut w = sortie(vec![mortar(8.0)]);
        assert!(w.order_by_trigger(
            Thing::Unit(1),
            ScriptCommand::Bombard,
            Aim::On(Thing::Unit(3))
        ));
        run(&mut w, 3.0);
        assert!(matches!(w.units[1].errand, Some(Errand::Bombard(_))));
        w.kill(3);
        run(&mut w, 2.0);
        assert!(!matches!(w.units[1].errand, Some(Errand::Bombard(_))));
        assert!(w.units[1].shelling.is_none());
    }

    #[test]
    fn a_marching_regiment_takes_a_member_back_only_once_it_returns() {
        let mut w = sortie(vec![rifle(3.0, 25.0)]);
        w.organizations[0].operational_range = 5.0;
        // Wide enough to hold it as the regiment's position trails its
        // leader.
        w.organizations[0].control_range = 6.0;
        order(
            &mut w,
            1,
            crate::Command::Move {
                organization: 0,
                to: [30.0, 10.0],
                facing: None,
            },
        );
        run(&mut w, 1.0);
        assert!(w.order_by_trigger(
            Thing::Unit(1),
            ScriptCommand::Kill,
            Aim::On(Thing::Organization(1))
        ));
        // Inside the zone all along, it's left to its order.
        run(&mut w, 2.0);
        assert_eq!(w.units[1].errand, Some(Errand::Fight));
        // Out of it and back, it's taken back.
        w.units[1].position = [w.units[0].position[0], 25.0];
        run(&mut w, 1.5);
        assert_eq!(w.units[1].errand, Some(Errand::Fight));
        w.units[1].position = w.units[0].position;
        run(&mut w, 1.5);
        assert_eq!(w.units[1].errand, None);
    }
}
