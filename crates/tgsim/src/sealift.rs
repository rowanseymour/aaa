//! Deliveries by water: a boat that sails to the shore by where its cargo
//! goes, puts it out one at a time, and sails back to where it came from
//! ([deliveries#trigger-deliveries]).
//!
//! [deliveries#trigger-deliveries]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/deliveries.toml

use tgdata::{Id, Sealift};
use tgmap::{Domain, Tile};

use crate::delivery::Cargo;
use crate::summons::rings;
use crate::{Left, Notice, World, deploy_point, heading};

/// How many rings round where a boat's sent from it may appear in, a
/// world unit apart.
const APPEAR_RINGS: u32 = 8;

/// How many rings round the point it's put out to a regiment's banner
/// may stand in instead, a world unit apart.
const BANNER_RINGS: u32 = 4;

/// What a boat has aboard.
#[derive(Clone)]
enum Aboard {
    /// What it's yet to begin putting out.
    Cargo(Cargo),
    /// The organization it's putting out, by index into
    /// [`World::organizations`], once its first member is out.
    Organization(usize),
    /// Nothing, its cargo sunk with it.
    Lost,
}

/// Hashed as what it's put out, its cargo being its template's.
impl crate::hash::Digest for Aboard {
    fn digest(&self, h: &mut crate::hash::Hasher) {
        match *self {
            Aboard::Organization(r) => Some(r),
            Aboard::Cargo(_) | Aboard::Lost => None,
        }
        .digest(h);
    }
}

/// Where a boat is in its trip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leg {
    /// Sailing to its landing point.
    Out,
    /// Putting out what it brings, the next at this game time.
    Unloading(f32),
    /// Sailing back to where it came from.
    Back,
    /// Back where it came from with what it brought still aboard, which
    /// it never puts out, staying on the map.
    Stranded,
    /// Off the map, or sunk.
    Over,
}

crate::hash::digest_enum!(Leg {
    Out,
    Unloading(at),
    Back,
    Stranded,
    Over
});

/// A boat bringing an organization ashore.
#[derive(Clone)]
pub struct Boat {
    /// The boat, by index into [`World::units`].
    pub unit: usize,
    pub owner: u32,
    /// Where it came from, and goes back to.
    pub from: [f32; 2],
    /// The water by the shore it puts its cargo out on.
    pub landing: [f32; 2],
    pub leg: Leg,
    aboard: Aboard,
    /// How many members it's put out.
    released: usize,
    /// Whether what it put out has been sent on.
    sent: bool,
    sealift: Sealift,
    /// The template of what it brings.
    template: Id,
    /// The name a trigger gave what it brings, empty for none.
    name: String,
}

crate::hash::digest!(Boat {
    unit, owner, from, landing, leg, aboard, released, sent, template, name,
} skip {
    // Fixed by the game's data.
    sealift,
});

/// What a save keeps of a boat's trip ([saved-games#save-boat]).
///
/// [saved-games#save-boat]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/saved-games.toml
#[derive(Debug, Clone, PartialEq)]
pub struct SavedTrip {
    /// The template of what it brings.
    pub cargo: Id,
    /// Where it appeared, and goes back to.
    pub from: [f32; 2],
    pub landing: [f32; 2],
    /// Whether it has begun putting out what it brings, which, once all
    /// is out, is what has it taken off the map when it gets back.
    pub started: bool,
    /// How many it brings, and how many of those it has put out or no
    /// longer will.
    pub members: usize,
    pub delivered: usize,
    /// The thing id of the regiment it's putting out.
    pub regiment: Option<u32>,
    /// When it puts the next out, if it's unloading.
    pub unloading: Option<f32>,
    /// The name a trigger gave what it brings, empty for none.
    pub name: String,
}

impl Boat {
    /// The template of what it's yet to begin putting out.
    pub fn cargo(&self) -> Option<&Id> {
        match &self.aboard {
            Aboard::Cargo(c) => Some(c.template()),
            _ => None,
        }
    }

    /// The organization it's putting out, by index into
    /// [`World::organizations`], once its first member is out.
    pub fn organization(&self) -> Option<usize> {
        match self.aboard {
            Aboard::Organization(r) => Some(r),
            _ => None,
        }
    }
}

impl World {
    /// Sends a boat from `from` to put what `template` raises ashore by
    /// `to` for `player`, as a trigger does, naming it `name`; false,
    /// with nothing made, for what no boat carries or where it can't be
    /// landed.
    pub(crate) fn sail_in_named(
        &mut self,
        player: u32,
        template: &Id,
        from: [f32; 2],
        to: [f32; 2],
        name: &str,
    ) -> bool {
        let Some(sealift) = self.rules.sealifts.get(template).cloned() else {
            return false;
        };
        let Some(mut organization) = self.rules.raisable.get(template).cloned() else {
            return false;
        };
        organization.owner = player;
        if self.sides.player(player).is_none() {
            return false;
        }
        let facing = heading(from, to).unwrap_or(crate::summons::FACING);
        let (shape, domain) = self.made_body(&sealift.transport);
        let spots = rings(from, facing, 1.0, APPEAR_RINGS);
        let Some(at) = self.first_clear_on(spots, facing, shape, domain, &self.blocking()) else {
            return false;
        };
        let Some(landing) = self.landing_point(at, to) else {
            return false;
        };
        let Some(r) = self.raise(&sealift.transport, player, at, facing) else {
            return false;
        };
        let unit = self.organizations[r].units[0];
        self.order_move(r, landing, None);
        self.boats.push(Boat {
            unit,
            owner: player,
            from: at,
            landing,
            leg: Leg::Out,
            aboard: Aboard::Cargo(Cargo::Organization(Box::new(organization))),
            released: 0,
            sent: false,
            sealift,
            template: template.clone(),
            name: name.to_string(),
        });
        true
    }

    /// The boat on a trip whose unit is at `u`, by index into
    /// [`World::boats`].
    pub fn boat_of(&self, u: usize) -> Option<usize> {
        (self.boats.iter()).position(|b| b.unit == u && b.leg != Leg::Over)
    }

    /// What a save keeps of the trip of the boat at `b`
    /// ([saved-games#save-boat]): sailing out, unloading, sailing back,
    /// or stranded with what it brought still aboard.
    ///
    /// [saved-games#save-boat]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/saved-games.toml
    pub fn saved_trip(&self, b: usize) -> SavedTrip {
        let boat = &self.boats[b];
        let members = match &boat.aboard {
            Aboard::Cargo(cargo) => cargo.members(),
            &Aboard::Organization(r) => self.organizations[r].units.len(),
            Aboard::Lost => boat.released,
        };
        let r = self.units[boat.unit].organization;
        let (started, delivered, unloading) = match (&boat.aboard, boat.leg) {
            (Aboard::Cargo(_), Leg::Out) => (false, 0, None),
            (Aboard::Cargo(_), Leg::Unloading(due)) => (false, 0, Some(due)),
            // Stranded, all it brings being as good as out: going round
            // its loop, it's unloading again whenever it stops.
            (Aboard::Cargo(_), _) => {
                let unloading = (!self.underway(r)).then_some(self.time);
                (false, members, unloading)
            }
            (_, Leg::Unloading(due)) => (true, boat.released, Some(due)),
            _ => (true, members, None),
        };
        SavedTrip {
            cargo: boat.template.clone(),
            from: boat.from,
            landing: boat.landing,
            started,
            members,
            delivered,
            // A single thing is no regiment to put more into.
            regiment: (boat.organization())
                .filter(|&r| !self.lone(r))
                .map(|r| self.organizations[r].id),
            unloading,
            name: boat.name.clone(),
        }
    }

    /// Sets the boats a saved game had on a trip going on with it
    /// ([saved-games#load-boat-carries-on]): each boat, a unit already
    /// with its route, sails on, puts out what it has yet to, and sails
    /// back, as in play. Which way it's going is told by whether it has
    /// begun putting its cargo out ([saved-games#load-boat-way-back]);
    /// those still aboard are made again from its cargo's template into
    /// the regiment it's putting out ([saved-games#load-boat-passengers]).
    /// A ship's boat, with no point it appeared at, is left where it is.
    ///
    /// [saved-games#load-boat-carries-on]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/saved-games.toml
    /// [saved-games#load-boat-way-back]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/saved-games.toml
    /// [saved-games#load-boat-passengers]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/saved-games.toml
    pub(crate) fn resume_boats(&mut self, afloat: &[tgmap::Afloat]) {
        for saved in afloat {
            let transport = &saved.transport;
            let Some(Some(from)) = transport.summon else {
                log::warn!("boat {}: a ship's boat isn't resumed", saved.id);
                continue;
            };
            let template = Id::from(transport.template.as_str());
            let Some(sealift) = self.rules.sealifts.get(&template).cloned() else {
                log::warn!("boat {}: no boat carries {template}", saved.id);
                continue;
            };
            let Some(unit) = self.units.iter().position(|u| u.id == saved.id) else {
                continue;
            };
            let owner = self.organizations[self.units[unit].organization].owner;
            let cargo = || {
                let mut organization = self.rules.raisable.get(&template)?.clone();
                organization.owner = owner;
                Some(Aboard::Cargo(Cargo::Organization(Box::new(organization))))
            };
            let all_out = transport.delivered >= transport.to_deliver;
            let (aboard, released, leg) = if !transport.started {
                let Some(aboard) = cargo() else {
                    log::warn!("boat {}: {template} can't be raised", saved.id);
                    continue;
                };
                let leg = match (all_out, saved.unloading) {
                    (true, _) => Leg::Stranded,
                    (false, Some(due)) => Leg::Unloading(due),
                    (false, None) => Leg::Out,
                };
                (aboard, 0, leg)
            } else {
                let regiment = (transport.last_delivered.filter(|&id| id != 0))
                    .and_then(|id| self.organizations.iter().position(|o| o.id == id));
                // With its regiment gone, or a single thing out, there's
                // no more to come.
                let (aboard, released) = match regiment {
                    Some(r) if !all_out => {
                        (Aboard::Organization(r), self.refill_aboard(r, &template))
                    }
                    Some(r) => (Aboard::Organization(r), self.organizations[r].units.len()),
                    None => (Aboard::Lost, transport.delivered as usize),
                };
                let leg = match saved.unloading {
                    Some(due) => Leg::Unloading(due),
                    None => Leg::Back,
                };
                (aboard, released, leg)
            };
            // In play it's sent on once its leader's ashore, so one saved
            // before then has no order yet, and is sent on when it is.
            let sent = match aboard {
                Aboard::Organization(r) => {
                    let leader = self.organizations[r].primary.unwrap_or(0);
                    leader < released && self.underway(r)
                }
                _ => false,
            };
            self.boats.push(Boat {
                unit,
                owner,
                from,
                landing: transport.destination,
                leg,
                aboard,
                released,
                sent,
                sealift,
                template,
                name: transport.delivered_name.clone().unwrap_or_default(),
            });
        }
    }

    /// Whether the organization at `r` is a boat on its trip, which goes
    /// where its trip takes it.
    pub fn ferrying(&self, r: usize) -> bool {
        (self.boats.iter()).any(|b| b.leg != Leg::Over && self.units[b.unit].organization == r)
    }

    /// Where a boat at `at` lands what it brings for `to`: the centre of
    /// the last tile of its own water on the straight line to `to` before
    /// the line reaches the land `to` stands on, if that tile or one
    /// round it is of that land.
    fn landing_point(&self, at: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        let water = |t: Tile| self.pathing.joined(Domain::Naval, at, t.centre());
        let land = |t: Tile| self.pathing.joined(Domain::Land, to, t.centre());
        let mut last = None;
        for tile in tiles_along(at, to) {
            if land(tile) {
                break;
            }
            if water(tile) {
                last = Some(tile);
            }
        }
        let last = last?;
        let mut near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| last.offset(dx, dy)));
        near.any(land).then(|| last.centre())
    }

    /// Takes boats on their trips: out to their landing points, putting
    /// out what they bring, and back.
    pub(crate) fn sail(&mut self) {
        for b in 0..self.boats.len() {
            self.send_ashore(b);
            let boat = &self.boats[b];
            if boat.leg == Leg::Over {
                continue;
            }
            if !self.units[boat.unit].alive() {
                self.sunk(b);
                continue;
            }
            if boat.leg == Leg::Stranded {
                continue;
            }
            let r = self.units[boat.unit].organization;
            match boat.leg {
                Leg::Out if !self.underway(r) => {
                    self.boats[b].leg = Leg::Unloading(self.time);
                    self.unload(b);
                }
                Leg::Unloading(_) => self.unload(b),
                // One that put nothing ashore stays, as the game has it.
                Leg::Back if !self.underway(r) && self.boats[b].cargo().is_some() => {
                    self.boats[b].leg = Leg::Stranded;
                }
                Leg::Back if !self.underway(r) => {
                    let unit = &mut self.units[self.boats[b].unit];
                    unit.left = Some(Left::Disbanded(self.time));
                    self.boats[b].leg = Leg::Over;
                }
                _ => {}
            }
        }
    }

    /// Has the boat at `b`, sunk, lose what it's yet to put out.
    fn sunk(&mut self, b: usize) {
        let boat = &mut self.boats[b];
        boat.leg = Leg::Over;
        match boat.aboard {
            Aboard::Organization(r) => self.organizations[r].arriving = false,
            _ => boat.aboard = Aboard::Lost,
        }
    }

    /// Puts out what the boat at `b` brings that's due, and sends it back
    /// once there's no more.
    fn unload(&mut self, b: usize) {
        while let Leg::Unloading(due) = self.boats[b].leg {
            if due > self.time + crate::TICK / 100.0 {
                return;
            }
            let more = self.put_ashore(b);
            let boat = &mut self.boats[b];
            if !more {
                boat.leg = Leg::Back;
                let (r, from) = (self.units[boat.unit].organization, boat.from);
                self.order_move(r, from, None);
                return;
            }
            boat.leg = Leg::Unloading(due + boat.sealift.delay);
        }
    }

    /// Puts out the next of what the boat at `b` brings, its organization
    /// with the first; false when there's none left to.
    fn put_ashore(&mut self, b: usize) -> bool {
        let boat = &self.boats[b];
        let unit = &self.units[boat.unit];
        let deploy = boat.sealift.deploy;
        let made = deploy_point(unit.position, unit.facing, deploy.creation);
        let goes = deploy_point(unit.position, unit.facing, deploy.deployment);
        let facing = heading(made, goes).unwrap_or(unit.facing);
        if let Aboard::Cargo(Cargo::Organization(cargo)) = &self.boats[b].aboard {
            // With no room for it ashore, it stays aboard.
            let Some(r) = self.come_ashore(b, (**cargo).clone(), goes, facing) else {
                return false;
            };
            self.boats[b].aboard = Aboard::Organization(r);
        }
        let boat = &mut self.boats[b];
        let Aboard::Organization(r) = boat.aboard else {
            return false;
        };
        let p = boat.released;
        let Some(&u) = self.organizations[r].units.get(p) else {
            self.organizations[r].arriving = false;
            return false;
        };
        boat.released += 1;
        let organization = &self.organizations[r];
        let place = tgmap::from_local(organization.position, facing, organization.offset_of(p));
        let full = self.max_health(u);
        let unit = &mut self.units[u];
        (unit.awaited, unit.health) = (false, full);
        unit.stand_at(made, facing);
        // Walking out to its place, it has to get right there.
        unit.take(vec![place], true);
        unit.walking_out = true;
        true
    }

    /// Puts `organization`, which the boat at `b` brings, on the map with
    /// its banner at `at`, or the nearest open spot to it, facing
    /// `facing`, its members all still aboard; none, with the side told,
    /// where there's no open spot.
    fn come_ashore(
        &mut self,
        b: usize,
        mut organization: tgmap::Organization,
        at: [f32; 2],
        facing: [f32; 2],
    ) -> Option<usize> {
        let leader = organization.primary.unwrap_or(0);
        let shape = organization.members.get(leader)?.shape;
        let spots = rings(at, facing, 1.0, BANNER_RINGS);
        let Some(stand) = self.first_clear(spots, facing, shape, &self.blocking()) else {
            let player = self.boats[b].owner;
            let template = organization.template.clone();
            self.notices.push(Notice::NotCreated { player, template });
            return None;
        };
        organization.place(stand, facing);
        let r = self.add_new_organization(organization);
        let organization = &mut self.organizations[r];
        (organization.position, organization.facing) = (stand, facing);
        organization.arriving = true;
        for &u in &organization.units {
            self.units[u].awaited = true;
        }
        // Only a regiment takes the name, not a single thing.
        let name = std::mem::take(&mut self.boats[b].name);
        if !name.is_empty() && !self.lone(r) {
            let id = self.organizations[r].id;
            self.triggers.names.push((name, id));
        }
        log::debug!(
            "{} {} coming ashore from {}",
            self.organizations[r].template,
            self.organizations[r].id,
            self.boats[b].sealift.transport
        );
        Some(r)
    }

    /// Sends what the boat at `b` put out on to the landing point once
    /// its leader's ashore.
    fn send_ashore(&mut self, b: usize) {
        let boat = &self.boats[b];
        let (Some(r), false) = (boat.organization(), boat.sent) else {
            return;
        };
        let landing = boat.landing;
        let organization = &self.organizations[r];
        let ashore = |u: usize| !self.units[u].awaited && !self.units[u].walking_out;
        if organization.leader_unit().is_some_and(ashore) {
            self.boats[b].sent = true;
            // The boat's landing point, not where it was sent, as the
            // game has it.
            self.order_move(r, landing, None);
        }
    }

    /// The upkeep of what the boat at `b` has yet to begin putting out,
    /// which it costs its owner in its place.
    pub(crate) fn boat_ledger(&self, b: usize) -> crate::Ledger {
        let upkeep = match &self.boats[b].aboard {
            Aboard::Cargo(Cargo::Organization(o)) if self.boats[b].leg != Leg::Over => {
                self.commission_ledger(o).upkeep
            }
            _ => Default::default(),
        };
        crate::Ledger {
            upkeep,
            ..Default::default()
        }
    }
}

/// The tiles the straight line from `from` to `to` passes through, in
/// order, both ends' included.
fn tiles_along(from: [f32; 2], to: [f32; 2]) -> Vec<Tile> {
    let size = tgmap::pathing::CELL_SIZE;
    let (mut tile, last) = (Tile::at(from), Tile::at(to));
    let way = [to[0] - from[0], to[1] - from[1]];
    let step = way.map(|d| if d > 0.0 { 1 } else { -1 });
    // How far along the line, as a fraction of it, the next tile edge
    // on each axis is, and how far each tile across takes it.
    let next = |axis: usize, at: i32| {
        if way[axis] == 0.0 {
            return f32::INFINITY;
        }
        let edge = (at + i32::from(step[axis] > 0)) as f32 * size;
        (edge - from[axis]) / way[axis]
    };
    let mut crossing = [next(0, tile.x), next(1, tile.y)];
    let across = way.map(|d| {
        if d == 0.0 {
            f32::INFINITY
        } else {
            size / d.abs()
        }
    });
    let mut tiles = vec![tile];
    while tile != last && tiles.len() < 100_000 {
        let axis = usize::from(crossing[1] < crossing[0]);
        if crossing[axis] > 1.0 {
            break;
        }
        match axis {
            0 => tile.x += step[0],
            _ => tile.y += step[1],
        }
        crossing[axis] += across[axis];
        tiles.push(tile);
    }
    tiles
}

#[cfg(test)]
mod tests {
    use tgdata::{DeployPoints, Id, Sealift, Shape};
    use tgmap::{Domain, Tile};

    use super::Leg;
    use crate::World;
    use crate::testing::*;

    /// Open ground whose east, from 60 on, is sea, with a boat that
    /// carries a [`raised_company`] three abreast and a lone
    /// [`truck`] ashore.
    fn coast() -> World {
        let mut w = headquarters();
        for y in 0..w.pathing.side as i32 {
            for x in 30..w.pathing.side as i32 {
                w.pathing.set(Tile::new(x, y), Domain::Naval);
            }
        }
        let mut boat = member(0, [0.0, 0.0], 3.0);
        boat.template = "boat".into();
        let boat = organization(0, "boat", 0, boat);
        w.rules.raisable.insert("boat".into(), boat);
        let body = crate::Body {
            shape: Shape::Circle { radius: 1.0 },
            water: true,
        };
        w.rules.bodies.insert("boat".into(), body);
        let mut company = raised_company(&mut w, 1);
        company.formations[0].offsets = vec![[-2.0, 0.0], [2.0, 0.0], [0.0, 0.0]];
        company.primary = Some(2);
        w.rules.raisable.insert("company".into(), company);
        let sealift = Sealift {
            transport: "boat".into(),
            delay: 0.5,
            deploy: DeployPoints {
                creation: [0.0, 2.5],
                deployment: [0.0, 8.0],
            },
        };
        w.rules.sealifts.insert("company".into(), sealift.clone());
        w.rules.sealifts.insert("truck".into(), sealift);
        w
    }

    fn sail(w: &mut World, template: &str, from: [f32; 2], to: [f32; 2], name: &str) -> bool {
        w.sail_in_named(1, &Id::from(template), from, to, name)
    }

    #[test]
    fn a_boat_lands_its_regiment_on_the_shore_on_its_way_and_sails_back() {
        let mut w = coast();
        assert!(sail(
            &mut w,
            "company",
            [70.0, 40.0],
            [30.0, 40.0],
            "Marines"
        ));
        let boat = w.boats[0].unit;
        assert_eq!(w.units[boat].position, [70.0, 40.0]);
        assert_eq!(w.units[boat].domain, Domain::Naval);
        // Its trip is its own: nobody orders it about.
        let r = w.units[boat].organization;
        assert!(!w.commands(1, r));
        // The last tile of its water before the land, at the line's end.
        assert_eq!(w.boats[0].landing, [61.0, 41.0]);
        run_until(&mut w, 30.0, |w| w.boats[0].organization().is_some());
        let r = w.boats[0].organization().unwrap();
        let out = |w: &World| {
            (w.organizations[r].units.iter())
                .filter(|&&u| !w.units[u].awaited)
                .count()
        };
        assert_eq!(out(&w), 1);
        // The banner stands 8 ahead of the boat, ashore.
        let banner = w.organizations[r].position;
        assert!(banner[0] < 60.0, "{banner:?}");
        assert_eq!(w.organizations[r].hq, None);
        let named = ("Marines".to_string(), w.organizations[r].id);
        assert!(w.triggers.names.contains(&named));
        // One more every half second.
        run(&mut w, 0.5);
        assert_eq!(out(&w), 2);
        run(&mut w, 0.5);
        assert_eq!(out(&w), 3);
        // Then back where it came from, and gone.
        run_until(&mut w, 30.0, |w| w.boats[0].leg == Leg::Over);
        assert!(w.units[boat].left.is_some());
        assert!(near(w.units[boat].position, [70.0, 40.0]));
        // The regiment was sent back to the landing point, so it waits
        // at the water's edge.
        run_until(&mut w, 60.0, |w| !w.underway(r));
        let at = w.organizations[r].position;
        assert!(at[0] > 54.0 && at[0] < 61.0, "{at:?}");
    }

    #[test]
    fn a_boat_appears_on_the_nearest_water_or_not_at_all() {
        let mut w = coast();
        // Four inland, it appears on the water's edge.
        assert!(sail(&mut w, "company", [56.0, 40.0], [30.0, 40.0], ""));
        let at = w.units[w.boats[0].unit].position;
        assert!(at[0] >= 60.0 && at[0] <= 64.0, "{at:?}");
        // More than 8 inland, nothing's made.
        let (units, boats) = (w.units.len(), w.boats.len());
        assert!(!sail(&mut w, "company", [40.0, 40.0], [30.0, 40.0], ""));
        assert_eq!((w.units.len(), w.boats.len()), (units, boats));
    }

    #[test]
    fn a_boat_sent_to_the_water_or_with_nothing_to_carry_is_never_made() {
        let mut w = coast();
        assert!(!sail(&mut w, "company", [70.0, 40.0], [75.0, 20.0], ""));
        assert!(!sail(&mut w, "boat", [70.0, 40.0], [30.0, 40.0], ""));
        assert!(w.boats.is_empty() && w.organizations.is_empty());
    }

    #[test]
    fn a_boat_sunk_on_its_way_brings_nothing_and_carries_its_cargos_upkeep_till_then() {
        let mut w = coast();
        let before = w.ledger(1).upkeep;
        assert!(sail(&mut w, "company", [70.0, 40.0], [30.0, 40.0], ""));
        assert_ne!(w.ledger(1).upkeep, before);
        run(&mut w, 1.0);
        w.kill(w.boats[0].unit);
        run(&mut w, 30.0);
        assert_eq!(w.boats[0].leg, Leg::Over);
        assert!(w.boats[0].organization().is_none());
        assert_eq!(w.organizations.len(), 1);
    }

    #[test]
    fn a_boat_with_no_room_ashore_stays_with_its_cargo_for_good() {
        let mut w = coast();
        // A rock over the shore where the regiment would stand.
        w.scenery.push(tgmap::Obstacle {
            position: [52.0, 41.0],
            facing: [0.0, 1.0],
            shape: Shape::Circle { radius: 8.0 },
            soft: Shape::Circle { radius: 8.0 },
        });
        let before = w.ledger(1).upkeep;
        assert!(sail(&mut w, "company", [70.0, 40.0], [30.0, 40.0], ""));
        run_until(&mut w, 60.0, |w| w.boats[0].leg == Leg::Stranded);
        let failed = crate::Notice::NotCreated {
            player: 1,
            template: "company".into(),
        };
        assert!(w.notices.contains(&failed));
        let boat = w.boats[0].unit;
        assert!(w.units[boat].alive());
        assert!(near(w.units[boat].position, [70.0, 40.0]));
        run(&mut w, 10.0);
        assert!(w.units[boat].alive());
        assert_eq!(w.organizations.len(), 1);
        assert_ne!(w.ledger(1).upkeep, before);
    }

    /// What a save keeps of the boat at `b`'s trip, as this project's
    /// saves write it.
    fn saved_boat(w: &World, b: usize) -> tgmap::Afloat {
        let trip = w.saved_trip(b);
        tgmap::Afloat {
            id: w.units[w.boats[b].unit].id,
            transport: tgck::map::Transport {
                version: 6,
                template: trip.cargo.to_string(),
                layout: None,
                destination: trip.landing,
                started: trip.started,
                assigned: true,
                to_deliver: trip.members as u32,
                delivered: trip.delivered as u32,
                old: None,
                last_delivered: Some(trip.regiment.unwrap_or(0)),
                next_slot: 0,
                cargo_cost: Vec::new(),
                cargo_upkeep: Vec::new(),
                summon: Some(Some(trip.from)),
                delivered_name: Some(trip.name.clone()),
                hq: Some(0),
            },
            unloading: trip.unloading,
        }
    }

    /// Sails a company in on [`coast`] until `until` holds, then has the
    /// boat's trip saved, put away and resumed from what was saved, as
    /// loading does, those still aboard left out as in AA's saves.
    fn resumed(until: impl Fn(&World) -> bool) -> World {
        let mut w = coast();
        assert!(sail(
            &mut w,
            "company",
            [70.0, 40.0],
            [30.0, 40.0],
            "Marines"
        ));
        run_until(&mut w, 60.0, until);
        let saved = saved_boat(&w, 0);
        if let Some(r) = w.boats[0].organization() {
            let released = w.boats[0].released;
            w.organizations[r].units.truncate(released);
        }
        w.boats.clear();
        w.resume_boats(&[saved]);
        w
    }

    /// The companies on the map, by index into [`World::organizations`].
    fn companies(w: &World) -> Vec<usize> {
        (0..w.organizations.len())
            .filter(|&r| w.organizations[r].template.as_str() == "company")
            .collect()
    }

    #[test]
    fn a_saved_boat_goes_on_with_its_trip_and_puts_all_it_brings_out_once() {
        type Until = fn(&World) -> bool;
        let stages: [(&str, Until); 5] = [
            ("sailing out", |w| w.time >= 1.0),
            ("one out", |w| w.boats[0].released == 1),
            ("two out", |w| w.boats[0].released == 2),
            ("all out", |w| w.boats[0].released == 3),
            ("sailing back", |w| w.boats[0].leg == Leg::Back),
        ];
        for (stage, until) in stages {
            let mut w = resumed(until);
            assert_eq!(w.boats.len(), 1, "{stage}");
            run_until(&mut w, 60.0, |w| w.boats[0].leg == Leg::Over);
            let boat = w.boats[0].unit;
            assert!(near(w.units[boat].position, [70.0, 40.0]), "{stage}");
            let companies = companies(&w);
            assert_eq!(companies.len(), 1, "{stage}");
            let units = &w.organizations[companies[0]].units;
            assert_eq!(units.len(), 3, "{stage}");
            assert!(units.iter().all(|&u| !w.units[u].awaited), "{stage}");
            let named = ("Marines".to_string(), w.organizations[companies[0]].id);
            assert!(w.triggers.names.contains(&named), "{stage}");
        }
    }

    #[test]
    fn a_saved_boat_tells_its_way_out_from_its_way_back() {
        let w = coast();
        let mut sailing = w.clone();
        assert!(sail(
            &mut sailing,
            "company",
            [70.0, 40.0],
            [30.0, 40.0],
            ""
        ));
        run(&mut sailing, 1.0);
        let out = sailing.saved_trip(0);
        assert!(!out.started && out.delivered == 0 && out.unloading.is_none());
        run_until(&mut sailing, 60.0, |w| w.boats[0].leg == Leg::Back);
        let back = sailing.saved_trip(0);
        assert!(back.started && back.delivered == 3 && back.unloading.is_none());
        assert_eq!(
            back.regiment,
            Some(sailing.organizations[companies(&sailing)[0]].id)
        );
        // A single thing is no regiment.
        let mut truck = w.clone();
        assert!(sail(&mut truck, "truck", [70.0, 40.0], [30.0, 40.0], ""));
        run_until(&mut truck, 60.0, |w| w.boats[0].leg == Leg::Back);
        let back = truck.saved_trip(0);
        assert!(back.started && back.delivered == 1 && back.regiment.is_none());
    }

    #[test]
    fn a_saved_stranded_boat_stays_with_its_cargo() {
        let mut w = coast();
        w.scenery.push(tgmap::Obstacle {
            position: [52.0, 41.0],
            facing: [0.0, 1.0],
            shape: Shape::Circle { radius: 8.0 },
            soft: Shape::Circle { radius: 8.0 },
        });
        let before = w.ledger(1).upkeep;
        assert!(sail(&mut w, "company", [70.0, 40.0], [30.0, 40.0], ""));
        run_until(&mut w, 60.0, |w| w.boats[0].leg == Leg::Stranded);
        let trip = w.saved_trip(0);
        assert!(!trip.started && trip.delivered == trip.members);
        let saved = saved_boat(&w, 0);
        w.boats.clear();
        w.resume_boats(&[saved]);
        assert_eq!(w.boats[0].leg, Leg::Stranded);
        run(&mut w, 10.0);
        assert!(w.units[w.boats[0].unit].alive());
        assert!(companies(&w).is_empty());
        assert_ne!(w.ledger(1).upkeep, before);
    }

    #[test]
    fn a_single_thing_brought_ashore_isnt_named() {
        let mut w = coast();
        assert!(sail(&mut w, "truck", [70.0, 40.0], [30.0, 40.0], "HQ"));
        run_until(&mut w, 30.0, |w| w.boats[0].organization().is_some());
        assert!(w.triggers.names.is_empty());
    }
}
