//! The `look` verb: what the screen tells the person playing, and nothing
//! the fog hides from them, in one reply whose sections always come in the
//! same order, a line for each thing, so two looks compare line by line.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::fog::{Fog, Look};
use crate::messages::{About, MessageLog};
use crate::{Local, Orders, Selection, Sim};

use super::verbs::{developing, usage};
use super::{interface, play};

/// What the screen has said since the last look, a line each, with when.
#[derive(Resource, Default)]
pub(crate) struct Said {
    lines: Vec<String>,
    /// The message log's next line not yet heard.
    next: u64,
    /// Where each objective stood at the last look, by its name.
    standings: HashMap<String, String>,
}

impl Said {
    fn hear(&mut self, at: f32, what: &str) {
        self.lines.push(format!("said {at:.1} {what}"));
    }
}

/// Hears the message log's new lines, as they're posted.
pub(crate) fn hear(mut said: ResMut<Said>, log: Option<Res<MessageLog>>, sim: Option<Res<Sim>>) {
    let (Some(log), Some(sim)) = (log, sim) else {
        return;
    };
    let next = said.next;
    for line in log.lines.iter().filter(|l| l.serial >= next) {
        let about = line.place.and_then(|p| p.about);
        said.hear(
            sim.0.time,
            &heard(&sim.0, line.kind.as_str(), &line.text, about),
        );
        said.next = line.serial + 1;
    }
}

/// A message as `look` says it, with the id of what it's about, which
/// clicking it in the log goes to.
fn heard(sim: &tgsim::World, kind: &str, text: &str, about: Option<About>) -> String {
    let id = about.map(|about| match about {
        About::Organization(r) => sim.organizations[r].id,
        About::Building(b) => sim.buildings[b].id,
    });
    let about = id.map_or(String::new(), |id| format!(" about {id}"));
    format!("message {}{about}: {text}", kind.to_lowercase())
}

/// Hears a subtitle the screen shows only in its own panel.
pub(crate) fn subtitle(said: &mut Said, at: f32, text: &str) {
    said.hear(at, &format!("subtitle: {text}"));
}

pub(crate) fn look(world: &mut World, args: &[&str]) -> Result<String, String> {
    let hidden = match args {
        [] => false,
        ["hidden"] => {
            developing(world)?;
            true
        }
        _ => return Err(usage("look")),
    };
    let mut lines = vec![time(world)];
    if let Ok(at) = super::camera::look_at(world, &[]) {
        let zoom = super::camera::zoom(world, &[]).unwrap_or_default();
        lines.push(format!("camera {at} zoom {zoom}"));
    }
    lines.extend(play::resources(world, &[])?.lines().map(String::from));
    let objectives = objectives(world);
    lines.extend(
        objectives
            .iter()
            .map(|(name, standing, text)| format!("objective {name} {standing}: {text}")),
    );
    lines.extend(said(world, &objectives));
    lines.push(selected(world));
    let buttons = interface::ui(world);
    let buttons = buttons.lines().filter(|l| !l.starts_with('#'));
    lines.extend(buttons.map(|b| format!("button {b}")));
    lines.extend(things(world, hidden));
    Ok(lines.join("\n"))
}

fn time(world: &World) -> String {
    let at = world.resource::<Sim>().0.time;
    let paused = world.get_resource::<Orders>().is_some_and(Orders::pausing);
    format!("time {at:.1}{}", if paused { " paused" } else { "" })
}

/// The objectives the side played holds, in the order they show: each
/// one's name, where it stands and what it says.
fn objectives(world: &World) -> Vec<(String, String, String)> {
    let sim = &world.resource::<Sim>().0;
    let Some(player) = world.resource::<Local>().0 else {
        return Vec::new();
    };
    let held = sim.objectives.get(&player).map_or(&[][..], |o| &o.0);
    (held.iter())
        .map(|o| {
            let standing = match o.standing {
                tgsim::Standing::Active => "active",
                tgsim::Standing::Completed => "completed",
                tgsim::Standing::Failed => "failed",
            };
            let secondary = if o.primary { "" } else { " secondary" };
            (
                o.name.clone(),
                format!("{standing}{secondary}"),
                o.text.clone(),
            )
        })
        .collect()
}

/// What's been said since the last look, and the objectives that have
/// come or changed since, which the side's objectives panel shows.
fn said(world: &mut World, objectives: &[(String, String, String)]) -> Vec<String> {
    let at = world.resource::<Sim>().0.time;
    let mut said = world.resource_mut::<Said>();
    for (name, standing, text) in objectives {
        if said.standings.get(name) != Some(standing) {
            said.hear(at, &format!("objective {name} {standing}: {text}"));
            said.standings.insert(name.clone(), standing.clone());
        }
    }
    std::mem::take(&mut said.lines)
}

fn selected(world: &World) -> String {
    let sim = &world.resource::<Sim>().0;
    let ids: Vec<String> = match *world.resource::<Selection>() {
        Selection::Nothing => return "selected nothing".into(),
        Selection::Organizations(ref rs) => (rs.iter())
            .map(|&r| sim.organizations[r].id.to_string())
            .collect(),
        Selection::Building(b) => vec![sim.buildings[b].id.to_string()],
        Selection::Flare(id) => vec![id.to_string()],
    };
    format!("selected {}", ids.join(" "))
}

/// A line for each building and organization the player knows of: theirs,
/// then others' in sight, then the buildings the fog shows as they were
/// last seen; and with `hidden`, the rest.
fn things(world: &World, hidden: bool) -> Vec<String> {
    let sim = &world.resource::<Sim>().0;
    let player = world.resource::<Local>().0;
    let fog = world.get_resource::<Fog>();
    let scenery = world.get_resource::<crate::banners::Scenery>();
    let relation = |owner: u32| match player.map(|p| sim.sides.relation(p, owner)) {
        Some(tgsim::Relation::Ally) => ", ally",
        Some(tgsim::Relation::Enemy) => ", enemy",
        Some(tgsim::Relation::Neutral) => ", neutral",
        _ => "",
    };
    let (mut mine, mut seen, mut known, mut unseen) = (vec![], vec![], vec![], vec![]);
    for (b, building) in sim.buildings.iter().enumerate() {
        let look = fog.map_or(Look::Shown, |f| f.building(b));
        // The fog keeps a picture of what's gone until it's seen gone.
        if building.gone() && look != Look::Remembered {
            continue;
        }
        let health = building.health / sim.building_max_health(b).max(f32::EPSILON);
        let [x, y] = building.position;
        let line = |health: f32, owner: u32| {
            format!(
                "building {} {} of kingdom {} at {x:.0} {y:.0}, health {:.0}%",
                building.template,
                building.id,
                owner,
                health * 100.0,
            )
        };
        match look {
            _ if Some(building.owner) == player => {
                mine.push(format!("mine {}", line(health, building.owner)));
            }
            Look::Shown => {
                let line = line(health, building.owner) + relation(building.owner);
                seen.push(format!("seen {line}"));
            }
            Look::Remembered => {
                let fog = fog.expect("a building's remembered only under the fog");
                let health = fog
                    .remembered_health(b)
                    .map_or(health, |(h, most)| h / most.max(f32::EPSILON));
                let owner = fog.owner(sim, b).unwrap_or(building.owner);
                let when = fog
                    .last_seen(b)
                    .map_or(String::new(), |t| format!(", last seen {t:.1}"));
                known.push(format!(
                    "known {}{}{when}",
                    line(health, owner),
                    relation(owner)
                ));
            }
            Look::Hidden if hidden => {
                let line = line(health, building.owner) + relation(building.owner);
                unseen.push(format!("hidden {line}"));
            }
            Look::Hidden => {}
        }
    }
    for r in 0..sim.organizations.len() {
        if sim.destroyed(r) || scenery.is_some_and(|s| s.unpickable(sim, r)) {
            continue;
        }
        let o = &sim.organizations[r];
        let survivors: Vec<usize> = sim.survivors(r).collect();
        let health: f32 = (survivors.iter())
            .map(|&u| match sim.max_health(u) {
                // One that can't be hurt is whole.
                most if most > 0.0 => sim.units[u].health / most,
                _ => 1.0,
            })
            .sum::<f32>()
            / survivors.len().max(1) as f32;
        let [x, y] = sim.centre(r);
        let moving = survivors.iter().any(|&u| sim.units[u].moving());
        let line = format!(
            "organization {} {} of kingdom {} at {x:.0} {y:.0}, {} units, health {:.0}%{}",
            o.template,
            o.id,
            o.owner,
            survivors.len(),
            health * 100.0,
            if moving { ", moving" } else { "" },
        );
        let shows = fog.is_none_or(|f| f.shows_organization(sim, r));
        match () {
            _ if Some(o.owner) == player => mine.push(format!("mine {line}")),
            _ if shows => seen.push(format!("seen {line}{}", relation(o.owner))),
            _ if hidden => unseen.push(format!("hidden {line}{}", relation(o.owner))),
            _ => {}
        }
    }
    [mine, seen, known, unseen].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing() -> World {
        let mut world = World::new();
        world.insert_resource(Sim(crate::orders::testing::fresh()));
        world.insert_resource(Local(Some(1)));
        world.init_resource::<Said>();
        world
    }

    #[test]
    fn the_players_things_come_before_others_in_sight() {
        let lines = things(&playing(), false);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("mine organization squad 1 of kingdom 1 at 10 10"));
        assert!(lines[1].starts_with("seen organization squad 3 of kingdom 2 at 10 20"));
    }

    #[test]
    fn an_objective_is_said_as_it_comes_and_as_it_changes() {
        let mut world = playing();
        let objective = |standing: &str| {
            [(
                "take".to_string(),
                standing.to_string(),
                "Take the town".to_string(),
            )]
        };
        assert_eq!(
            said(&mut world, &objective("active")),
            ["said 0.0 objective take active: Take the town"]
        );
        assert!(said(&mut world, &objective("active")).is_empty());
        assert_eq!(
            said(&mut world, &objective("completed")),
            ["said 0.0 objective take completed: Take the town"]
        );
    }

    #[test]
    fn a_message_says_what_it_is_about() {
        let sim = crate::orders::testing::fresh();
        assert_eq!(
            heard(
                &sim,
                "COMPANY_RECRUITED",
                "Squad recruited",
                Some(About::Organization(0))
            ),
            "message company_recruited about 1: Squad recruited"
        );
        assert_eq!(
            heard(&sim, "TUTORIAL", "Welcome", None),
            "message tutorial: Welcome"
        );
    }

    #[test]
    fn what_was_said_is_said_once() {
        let mut world = playing();
        world
            .resource_mut::<Said>()
            .hear(5.0, "message tutorial: Welcome");
        assert_eq!(
            said(&mut world, &[]),
            ["said 5.0 message tutorial: Welcome"]
        );
        assert!(said(&mut world, &[]).is_empty());
    }
}
