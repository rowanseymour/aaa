//! Watching how units' moves go, for developing the game: a line logged
//! each tick on the units asked for, and a warning on any unit that has a
//! route and gets nowhere along it.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use tgsim::{Blocker, Halted};

use super::verbs::{Reply, read_id, usage};
use crate::Sim;

/// Game seconds a unit with a route stands in one spot before it counts as
/// stuck.
const STUCK_AFTER: f32 = 10.0;

/// At most how many of a route's points a line gives.
const POINTS_TOLD: usize = 4;

/// What's watched of the match being played.
#[derive(Resource, Default)]
pub(crate) struct Watch {
    /// The units a line is logged on each tick, by id.
    traced: BTreeSet<u32>,
    /// The step last looked at.
    step: u64,
    /// For each unit with a route, by id, where it stands and the game
    /// time it was first seen there with nothing keeping it.
    stood: BTreeMap<u32, ([f32; 2], f32)>,
    /// The units warned of as stuck where they stand.
    warned: BTreeSet<u32>,
}

impl Watch {
    /// Looks at the match after a step: logs the traced units, and warns of
    /// each unit newly stuck.
    pub(crate) fn look(&mut self, sim: &tgsim::World) {
        if sim.steps == self.step {
            return;
        }
        self.step = sim.steps;
        let mut routed = BTreeSet::new();
        for (u, unit) in sim.units.iter().enumerate() {
            if !unit.alive() || unit.in_air() || !unit.moving() {
                continue;
            }
            routed.insert(unit.id);
            // What it stands for on purpose isn't time spent stuck.
            let kept = matches!(sim.halted(u), Some(Halted::Using | Halted::Group));
            let seen = self.stood.get(&unit.id).copied();
            let since = match seen {
                Some((at, since)) if at == unit.position && !kept => since,
                _ => {
                    self.stood.insert(unit.id, (unit.position, sim.time));
                    self.warned.remove(&unit.id);
                    continue;
                }
            };
            if sim.time - since >= STUCK_AFTER && self.warned.insert(unit.id) {
                warn!("stuck since {since:.1}: {}", told(sim, u));
            }
        }
        self.stood.retain(|id, _| routed.contains(id));
        self.warned.retain(|id| routed.contains(id));
        let unit = |id: u32| sim.units.iter().position(|unit| unit.id == id);
        self.traced
            .retain(|&id| unit(id).is_some_and(|u| sim.units[u].alive()));
        for u in self.traced.iter().filter_map(|&id| unit(id)) {
            info!("at {:.3}: {}", sim.time, told(sim, u));
        }
    }

    /// The units stuck, by index: each has had a route for
    /// [`STUCK_AFTER`] without leaving where it stands.
    fn stuck(&self, sim: &tgsim::World) -> Vec<usize> {
        (sim.units.iter().enumerate())
            .filter(|(_, unit)| {
                (self.stood.get(&unit.id))
                    .is_some_and(|&(_, since)| sim.time - since >= STUCK_AFTER)
            })
            .map(|(u, _)| u)
            .collect()
    }
}

/// Looks at the match after each of a frame's ticks, in a game run for
/// developing it or driven from its port, which can ask what's stuck.
pub(super) fn look(
    sim: Res<Sim>,
    dev: Option<Res<crate::Dev>>,
    driven: Option<Res<super::Remote>>,
    mut watch: ResMut<Watch>,
) {
    if dev.is_some_and(|d| d.0) || driven.is_some() {
        watch.look(&sim.0);
    }
}

/// The surviving units `word` names: an organization's, by its id, or one
/// by its own.
fn named(sim: &tgsim::World, word: &str) -> Result<Vec<usize>, String> {
    let id = read_id(word)?;
    let organization =
        (0..sim.organizations.len()).find(|&r| sim.organizations[r].id == id && !sim.destroyed(r));
    let units: Vec<usize> = match organization {
        Some(r) => sim.survivors(r).collect(),
        None => (sim.units.iter().enumerate())
            .filter(|(_, unit)| unit.id == id && unit.alive())
            .map(|(u, _)| u)
            .collect(),
    };
    match units.is_empty() {
        true => Err(format!("no unit or organization on the map is {}", id)),
        false => Ok(units),
    }
}

pub(super) fn trace(world: &mut World, args: &[&str]) -> Reply {
    match args {
        [] => {
            let traced = &world.resource::<Watch>().traced;
            let ids: Vec<String> = traced.iter().map(|&id| id.to_string()).collect();
            Ok(match ids.is_empty() {
                true => "tracing nothing".into(),
                false => format!("tracing {}", ids.join(" ")),
            })
        }
        ["off"] => {
            world.resource_mut::<Watch>().traced.clear();
            Ok(String::new())
        }
        [word] => {
            let sim = &world.resource::<Sim>().0;
            let ids: Vec<u32> = (named(sim, word)?.iter())
                .map(|&u| sim.units[u].id)
                .collect();
            world.resource_mut::<Watch>().traced.extend(ids);
            Ok(String::new())
        }
        _ => Err(usage("trace")),
    }
}

pub(super) fn stuck(world: &World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let units = match args {
        [] => stuck_units(world),
        [word] => (named(sim, word)?.into_iter())
            .map(|u| Stuck::of(sim, u))
            .collect(),
        _ => return Err(usage("stuck")),
    };
    let lines: Vec<&str> = units.iter().map(|s| s.how.as_str()).collect();
    Ok(match lines.is_empty() {
        true => "nothing stuck".into(),
        false => lines.join("\n"),
    })
}

/// A unit stuck, or asked about: its id, its organization's, and how its
/// move stands, in words.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Stuck {
    pub(crate) unit: u32,
    pub(crate) organization: u32,
    pub(crate) how: String,
}

impl Stuck {
    fn of(sim: &tgsim::World, u: usize) -> Stuck {
        let unit = &sim.units[u];
        Stuck {
            unit: unit.id,
            organization: sim.organizations[unit.organization].id,
            how: told(sim, u),
        }
    }
}

/// The units stuck where they stand.
pub(crate) fn stuck_units(world: &World) -> Vec<Stuck> {
    let sim = &world.resource::<Sim>().0;
    (world.resource::<Watch>().stuck(sim).into_iter())
        .map(|u| Stuck::of(sim, u))
        .collect()
}

/// How the move of the unit at `u` stands, in a line: what it is and
/// where, whether it's moving or why not, and its route.
fn told(sim: &tgsim::World, u: usize) -> String {
    let unit = &sim.units[u];
    let motion = sim.motion(u);
    let (template, id) = (unit.template.as_str(), unit.id);
    let organization = sim.organizations[unit.organization].id;
    let [x, y] = unit.position;
    let blocker = |b: Blocker| match b {
        Blocker::Ground(t) => format!("the ground at tile {} {}", t.x, t.y),
        Blocker::Building(b) => {
            let b = &sim.buildings[b];
            format!("building {} {}", b.template.as_str(), b.id)
        }
        Blocker::Scenery(s) => {
            let [x, y] = sim.scenery[s].position;
            format!("scenery at {x:.1} {y:.1}")
        }
        Blocker::Unit(v) => {
            let v = &sim.units[v];
            format!("unit {} {}", v.template.as_str(), v.id)
        }
    };
    let state = match (motion.halted, motion.blocked) {
        _ if unit.in_air() => "in the air".into(),
        (Some(Halted::Using), _) => "standing to use an ability".into(),
        (Some(Halted::Group), _) => "waiting for the rest of its group".into(),
        _ if motion.route.is_empty() => "no route".into(),
        (Some(Halted::Behind(s)), _) => format!("waiting {s:.1}s behind a unit going its way"),
        (Some(Halted::Place), _) => "waiting for its place in its formation".into(),
        (None, Some(b)) => format!("blocked by {}", blocker(b)),
        (None, None) if motion.speed <= 0.0 => "standing, at no speed".into(),
        (None, None) => format!("moving at {:.2}", motion.speed),
    };
    let mut said =
        format!("unit {template} {id} of organization {organization} at {x:.2} {y:.2}: {state}");
    if !motion.route.is_empty() {
        let points: Vec<String> = (motion.route.iter().take(POINTS_TOLD))
            .map(|[x, y]| format!("{x:.1} {y:.1}"))
            .collect();
        said += &format!("; route {}", points.join(" > "));
        if let Some(more) = motion.route.len().checked_sub(POINTS_TOLD + 1) {
            said += &format!(" and {} more", more + 1);
        }
    }
    if let Some([x, y]) = motion.goal {
        said += &format!("; to stop at {x:.1} {y:.1}");
    }
    for (id, till) in motion.through {
        said += &format!("; driving through unit {} till {till:.1}", id);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`crate::orders::testing::fresh`], its first squad sent off across
    /// the map and under way.
    fn sent() -> tgsim::World {
        let mut sim = crate::orders::testing::fresh();
        let command = tgsim::Command::Move {
            organization: 0,
            to: [30.0, 10.0],
            facing: None,
        };
        sim.apply(1, command).unwrap();
        for _ in 0..4 {
            sim.tick();
        }
        sim
    }

    fn watching(sim: tgsim::World) -> World {
        let mut world = World::new();
        world.insert_resource(Sim(sim));
        world.init_resource::<Watch>();
        world
    }

    #[test]
    fn a_line_says_where_a_unit_is_and_how_its_move_stands() {
        let sim = crate::orders::testing::fresh();
        let id = sim.units[0].id;
        let line = told(&sim, 0);
        assert_eq!(
            line,
            format!("unit soldier {id} of organization 1 at 10.00 10.00: no route")
        );
        let sim = sent();
        let line = told(&sim, 0);
        assert!(line.contains(": moving at "), "{line}");
        assert!(line.ends_with("30.0 10.0; to stop at 30.0 10.0"), "{line}");
    }

    #[test]
    fn stuck_says_how_a_unit_or_an_organizations_members_stand() {
        let world = watching(sent());
        assert_eq!(stuck(&world, &[]).unwrap(), "nothing stuck");
        let sim = &world.resource::<Sim>().0;
        let (unit, organization) = (sim.units[0].id, sim.organizations[0].id);
        let by_unit = stuck(&world, &[&unit.to_string()]).unwrap();
        assert!(by_unit.starts_with(&format!("unit soldier {unit} ")));
        let by_organization = stuck(&world, &[&organization.to_string()]).unwrap();
        assert!(by_organization.lines().any(|l| l == by_unit));
        assert!(stuck(&world, &["999"]).is_err());
        assert!(stuck(&world, &["squad"]).is_err());
    }

    #[test]
    fn a_unit_with_a_route_that_stays_put_counts_as_stuck_until_it_moves() {
        let mut sim = sent();
        let mut watch = Watch::default();
        watch.look(&sim);
        assert!(watch.stuck(&sim).is_empty());
        // Held where it is with its route, as a unit that can't get on is.
        let (u, at) = (0, sim.units[0].position);
        let hold = |sim: &mut tgsim::World, watch: &mut Watch, seconds: f32| {
            let until = sim.time + seconds;
            while sim.time < until {
                sim.tick();
                sim.units[u].position = at;
                watch.look(sim);
            }
        };
        hold(&mut sim, &mut watch, STUCK_AFTER - 1.0);
        assert!(watch.stuck(&sim).is_empty());
        hold(&mut sim, &mut watch, 2.0);
        assert_eq!(watch.stuck(&sim), [u]);
        sim.tick();
        watch.look(&sim);
        assert!(watch.stuck(&sim).is_empty());
    }

    #[test]
    fn trace_takes_a_unit_or_an_organization_and_drops_what_has_gone() {
        let mut world = watching(sent());
        assert_eq!(trace(&mut world, &[]).unwrap(), "tracing nothing");
        let sim = &world.resource::<Sim>().0;
        let organization = sim.organizations[0].id.to_string();
        let members: Vec<String> = (sim.survivors(0))
            .map(|u| sim.units[u].id.to_string())
            .collect();
        trace(&mut world, &[&organization]).unwrap();
        let tracing = format!("tracing {}", members.join(" "));
        assert_eq!(trace(&mut world, &[]).unwrap(), tracing);
        assert!(trace(&mut world, &["999"]).is_err());
        trace(&mut world, &["off"]).unwrap();
        assert_eq!(trace(&mut world, &[]).unwrap(), "tracing nothing");
    }
}
