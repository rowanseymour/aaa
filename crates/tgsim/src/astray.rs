//! Regiments' members sent off on moves of their own, out of formation,
//! and how they give up and go back to their regiments:
//! [triggers](../../../docs/spec/triggers.toml#kingdom-actors-in-area-move).

use crate::ARRIVAL_REACH;
use crate::{Order, TICK, World, within};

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

impl World {
    /// Sends the unit at `u`, a regiment's member, to `to` on its own, out
    /// of formation, at `pace` of its top speed, or all of it for 0.
    /// Whether it set off: what's dead, in the air or finds no route
    /// doesn't.
    pub(crate) fn send_astray(&mut self, u: usize, to: [f32; 2], pace: f32) -> bool {
        let unit = &self.units[u];
        if !unit.alive() || unit.in_air() {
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
        unit.closing = None;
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
            let reach = organization.control(&self.rules.guard_rules);
            let zone = self.pathing.zone(self.kept_together(r), reach);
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

    /// Where the members of the organization at `r` that haven't strayed
    /// stand on average.
    fn kept_together(&self, r: usize) -> [f32; 2] {
        let with: Vec<usize> = (self.survivors(r))
            .filter(|&u| self.units[u].astray.is_none())
            .collect();
        match with.is_empty() {
            true => self.centre(r),
            false => self.average(&with),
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
