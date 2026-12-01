//! A regiment's units given orders of their own, out of formation, and
//! how they give them up and go back to their regiments:
//! [triggers](../../../docs/spec/triggers.toml#who-takes-order).

use tgmap::Zone;

use crate::hash::{Digest, Hasher};
use crate::{ARRIVAL_REACH, Bombardment, Order, TICK, Target, World, within};

/// A move of its own that a regiment's member was ordered on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Astray {
    /// Where it was sent.
    pub(crate) to: [f32; 2],
    /// The share of its top speed it goes at.
    pub(crate) pace: f32,
    /// The tick it went out of its regiment's control zone, while it's
    /// out of it with no call to be.
    pub(crate) outside: Option<u64>,
}

crate::hash::digest!(Astray { to, pace, outside });

/// An order other than a move that a regiment's member carries out on its
/// own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Errand {
    /// Going after this very thing, however far that takes it.
    Attack(Target),
    /// Fighting as if its regiment were engaged.
    Fight,
    /// Shelling as this order has it, its [`Unit::shelling`](crate::Unit)
    /// what it shells now.
    Bombard(Bombardment),
    /// Heading back to its regiment, out of formation, once its own order
    /// is over, to stand once it's inside the regiment's control zone.
    Rejoin,
}

impl Digest for Errand {
    fn digest(&self, h: &mut Hasher) {
        match *self {
            Errand::Attack(t) => (0u8, t).digest(h),
            Errand::Fight => 1u8.digest(h),
            Errand::Bombard(b) => (2u8, b).digest(h),
            Errand::Rejoin => 3u8.digest(h),
        }
    }
}

impl World {
    /// Sends the unit at `u`, a regiment's member, to `to` on its own, out
    /// of formation, at `pace` of its top speed, or all of it for 0.
    /// Whether it set off: what's dead, in the air or finds no route
    /// doesn't.
    pub(crate) fn send_astray(&mut self, u: usize, to: [f32; 2], pace: f32) -> bool {
        let unit = &self.units[u];
        if !unit.alive() || unit.in_air() || unit.speed_max <= 0.0 {
            return false;
        }
        let there = within(unit.position, to, ARRIVAL_REACH);
        let route = match there {
            true => None,
            false => match self.plan(u, to, false, true) {
                Some(route) => Some(route),
                None => return false,
            },
        };
        let unit = &mut self.units[u];
        match route {
            Some(route) => unit.take_route(route, to, false),
            None => unit.halt(),
        }
        // A move is a new order, ending any other it had of its own.
        (unit.errand, unit.closing, unit.target, unit.shelling) = (None, None, None, None);
        let pace = match pace > 0.0 && pace < 1.0 {
            true => pace,
            false => 1.0,
        };
        unit.astray = Some(Astray {
            to,
            pace,
            outside: None,
        });
        true
    }

    /// Has each regiment's member on a move of its own look at where it is.
    /// Inside its regiment's control zone nothing pulls it back; outside,
    /// it keeps going only to a place inside the zone of a regiment that
    /// isn't running or routing. Otherwise, once it's been out for
    /// [`Rules::reattach_seconds`](crate::Rules), it gives up the move and
    /// goes back. A leader is where its regiment is, so it never strays.
    pub(crate) fn keep_astray(&mut self) {
        for u in 0..self.units.len() {
            let Some(astray) = self.units[u].astray else {
                continue;
            };
            let r = self.units[u].organization;
            if !self.units[u].alive() || self.lone(r) {
                self.units[u].astray = None;
                continue;
            }
            if self.pacer_unit(r) == Some(u) {
                continue;
            }
            let organization = &self.organizations[r];
            let zone = self.regiment_zone(r);
            let held = !organization.routing() && organization.order != Order::Run;
            let stays = zone.holds(self.units[u].position) || held && zone.holds(astray.to);
            let unit = &mut self.units[u];
            if stays {
                unit.astray = Some(Astray {
                    outside: None,
                    ..astray
                });
                continue;
            }
            let since = astray.outside.unwrap_or(self.ticks);
            unit.astray = Some(Astray {
                outside: Some(since),
                ..astray
            });
            if (self.ticks - since) as f32 * TICK >= self.rules.reattach_seconds {
                self.go_back(u);
            }
        }
    }

    /// The control zone of the organization at `r`, round its own
    /// position.
    fn regiment_zone(&self, r: usize) -> Zone {
        let organization = &self.organizations[r];
        let reach = organization.control(&self.rules.guard_rules);
        self.pathing.zone(organization.banner.at, reach)
    }

    /// Whether the unit at `u` is with its regiment: its leader, or inside
    /// its control zone.
    pub(crate) fn with_regiment(&self, u: usize) -> bool {
        let r = self.units[u].organization;
        self.pacer_unit(r) == Some(u) || self.regiment_zone(r).holds(self.units[u].position)
    }

    /// Sends the unit at `u`, a regiment's member, after `t` on its own,
    /// however far that takes it. Whether it took the order: one with no
    /// weapon for `t`, or that `t` isn't an enemy of, doesn't.
    pub(crate) fn attack_alone(&mut self, u: usize, t: Target) -> bool {
        let r = self.units[u].organization;
        let s = Target::Unit(u);
        let armed = (self.weapons(s).iter()).any(|w| self.can_target(s, w, t));
        if !armed || self.fighter(t).is_none() || !self.hostile(r, self.piece(t)) {
            return false;
        }
        let unit = &mut self.units[u];
        (unit.astray, unit.errand) = (None, Some(Errand::Attack(t)));
        (unit.target, unit.closing, unit.shelling) = (Some(t), None, None);
        unit.short = None;
        // Only leaving its regiment from here on counts towards being taken
        // back.
        unit.with = None;
        true
    }

    /// Has the unit at `u`, a regiment's member, fight on its own as if
    /// its regiment were engaged, from its place in the formation. Whether
    /// it took the order: one that can't move doesn't.
    pub(crate) fn fight_alone(&mut self, u: usize) -> bool {
        if self.units[u].speed_max <= 0.0 {
            return false;
        }
        let unit = &mut self.units[u];
        (unit.astray, unit.errand) = (None, Some(Errand::Fight));
        (unit.target, unit.closing, unit.shelling) = (None, None, None);
        unit.with = None;
        self.send_to_place(u);
        true
    }

    /// Sends the unit at `u` to its place in its regiment's formation.
    fn send_to_place(&mut self, u: usize) {
        let r = self.units[u].organization;
        let place = self.formation_places(r).into_iter().find(|&(v, _)| v == u);
        if let Some((_, place)) = place {
            let facing = self.organizations[r].facing;
            let exact = false;
            self.take_place(u, place, facing, exact);
        }
    }

    /// Ends the unit at `u`'s own order: with its regiment it stands where
    /// it is; away from it it heads back.
    pub(crate) fn end_errand(&mut self, u: usize) {
        let with = self.with_regiment(u);
        let unit = &mut self.units[u];
        (unit.errand, unit.closing, unit.shelling) = (None, None, None);
        unit.halt();
        if !with {
            self.units[u].errand = Some(Errand::Rejoin);
            self.head_back(u);
        }
    }

    /// Sends the unit at `u` towards its regiment's own position.
    fn head_back(&mut self, u: usize) {
        let r = self.units[u].organization;
        let to = self.organizations[r].banner.at;
        match self.plan(u, to, false, true) {
            Some(route) => self.units[u].take_route(route, to, false),
            None => self.units[u].errand = None,
        }
    }

    /// Calls off what the members of the organization at `r` were ordered
    /// alone, other than moves, which its own next move replaces.
    pub(crate) fn call_back(&mut self, r: usize) {
        for &u in &self.organizations[r].units {
            let unit = &mut self.units[u];
            if unit.errand.take().is_some() {
                (unit.closing, unit.shelling, unit.target) = (None, None, None);
            }
        }
    }

    /// Has each regiment's member on an order of its own carry on with it
    /// or give it up: one after a thing gives it up once the thing's gone
    /// or no longer an enemy, or joins its regiment's fight; one heading
    /// back stands once it's back with it.
    pub(crate) fn keep_errands(&mut self) {
        for u in 0..self.units.len() {
            let Some(errand) = self.units[u].errand else {
                continue;
            };
            let r = self.units[u].organization;
            if !self.units[u].alive() || self.lone(r) {
                self.units[u].errand = None;
                continue;
            }
            let engaged = !self.organizations[r].engaged.is_empty();
            match errand {
                Errand::Attack(t) => {
                    if self.fighter(t).is_none() || !self.hostile(r, self.piece(t)) {
                        self.end_errand(u);
                    } else if engaged && crate::supply::on_beat(self.ticks, u) {
                        // Drawn into its regiment's fight, as any member not
                        // fighting for it is.
                        self.units[u].errand = None;
                    }
                }
                Errand::Rejoin => {
                    if engaged || self.with_regiment(u) {
                        let unit = &mut self.units[u];
                        unit.errand = None;
                        unit.halt();
                    } else if !self.units[u].moving() && self.units[u].goal.is_none() {
                        self.head_back(u);
                    }
                }
                Errand::Fight | Errand::Bombard(_) => {}
            }
        }
    }

    /// Has the unit at `u` give up its move of its own and make its way
    /// back to its place in its regiment, as one cut off from it does.
    fn go_back(&mut self, u: usize) {
        let r = self.units[u].organization;
        self.units[u].astray = None;
        // One on its way is handed a copy of its route at its next look.
        if self.organizations[r].route_end.is_some() {
            let unit = &mut self.units[u];
            unit.halt();
            unit.with = None;
            return;
        }
        let place = self.formation_places(r).into_iter().find(|&(v, _)| v == u);
        let Some((_, place)) = place else {
            self.units[u].halt();
            return;
        };
        let facing = self.organizations[r].facing;
        self.take_place(u, place, facing, true);
        self.units[u].returning = self.units[u].goal.is_some();
    }
}
