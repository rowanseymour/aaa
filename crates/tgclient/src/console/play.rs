//! Verbs for the match itself: its kingdoms and outcome, what's on the
//! map, and the orders given there.

use bevy::prelude::*;
use tgrender::camera::RtsCamera;
use tgrender::space::map_point;

use crate::actions::Aim;
use crate::lobby::Lineup;
use crate::{Loaded, Local, Orders, Raising, Selection, Sim};
use tgdata::Id;
use tgsim::Action;

use super::Console;
use super::camera::place;
use super::verbs::{Reply, no_args, number, read_id, usage};

/// Turns the sun's colours to the preset `args` names at once, as a
/// trigger would, or lists the presets.
pub(crate) fn sun(world: &mut World, args: &[&str]) -> Reply {
    let game = world.resource::<Loaded>().game.clone();
    let presets = game.sun_presets();
    let ids = presets.iter().filter_map(|p| p.ids.as_ref());
    let [id] = args else {
        return match args {
            [] => Ok(ids.map(Id::to_string).collect::<Vec<_>>().join(" ")),
            _ => Err(usage("sun")),
        };
    };
    let id = Id::from(*id);
    if presets.iter().all(|p| p.ids.as_ref() != Some(&id)) {
        return Err(format!("no lighting preset \"{id}\""));
    }
    let sim = &mut world.resource_mut::<Sim>().0;
    let at = sim.time;
    (sim.triggers.suns).push(tgsim::SunChange {
        sun: id,
        at,
        seconds: 0.0,
    });
    Ok(String::new())
}

pub(crate) fn record(world: &mut World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let given = world.resource::<Orders>();
    let record = given.record();
    let orders = (record.given.iter())
        .filter(|g| matches!(g.action, Action::Order { .. }))
        .count();
    let said = format!(
        "{} steps, {orders} orders, hash {:016x}",
        sim.steps,
        sim.hash()
    );
    match args {
        [] => Ok(said),
        [file] => {
            let film = tghost::Film {
                setup: given.setup().clone(),
                record: record.clone(),
            };
            film.write(std::path::Path::new(file))?;
            Ok(said)
        }
        _ => Err(usage("record")),
    }
}

/// The player a word names, by name or id.
pub(crate) fn kingdom(sim: &tgsim::World, word: &str) -> Result<u32, String> {
    let players = &sim.sides.players;
    players
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(word) || read_id(word) == Ok(p.id))
        .map(|p| p.id)
        .ok_or_else(|| format!("no kingdom {word:?}; {}", kingdoms(sim, None)))
}

/// The map's kingdoms, marking `current`.
pub(super) fn kingdoms(sim: &tgsim::World, current: Option<u32>) -> String {
    let names: Vec<String> = sim
        .sides
        .players
        .iter()
        .map(|p| {
            let mark = if Some(p.id) == current { "*" } else { "" };
            format!("{mark}\"{}\" ({})", p.name, p.id)
        })
        .collect();
    format!("kingdoms: {}", names.join(", "))
}

/// Whether the match is over, and how it's come out for each side.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Outcome {
    pub(crate) over: bool,
    pub(crate) kingdoms: Vec<Came>,
}

/// How the match has come out for a kingdom.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Came {
    pub(crate) name: String,
    pub(crate) id: u32,
    /// playing, won or lost.
    pub(crate) outcome: &'static str,
}

impl Outcome {
    pub(crate) fn of(sim: &tgsim::World) -> Outcome {
        let kingdoms = sim.sides.players.iter().map(|p| Came {
            name: p.name.clone(),
            id: p.id,
            outcome: match sim.outcome(p.id) {
                tgsim::Outcome::Playing => "playing",
                tgsim::Outcome::Won => "won",
                tgsim::Outcome::Lost => "lost",
            },
        });
        Outcome {
            over: sim.over,
            kingdoms: kingdoms.collect(),
        }
    }

    pub(crate) fn text(&self) -> String {
        let sides: Vec<String> = (self.kingdoms.iter())
            .map(|k| format!("\"{}\" ({}) {}", k.name, k.id, k.outcome))
            .collect();
        let state = if self.over { "over" } else { "running" };
        format!("match {state}: {}", sides.join(", "))
    }
}

pub(crate) fn outcome(sim: &tgsim::World) -> String {
    Outcome::of(sim).text()
}

pub(crate) fn heroes(world: &World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let player = match args {
        [] => playing(world)?,
        [word] => kingdom(sim, word)?,
        _ => return Err(usage("heroes")),
    };
    let held: Vec<String> = (sim.heroes(player).iter())
        .map(|h| {
            let status = match h.unit {
                Some(u) => {
                    let r = sim.units[u].organization;
                    format!("leading {}", sim.organizations[r].id)
                }
                None if h.fallen => "fallen".into(),
                None => format!("at {:.0}% health", h.health * 100.0),
            };
            format!("{} {status}", h.hero)
        })
        .collect();
    Ok(match held.is_empty() {
        true => "no heroes".into(),
        false => held.join("\n"),
    })
}

pub(crate) fn save(world: &World, args: &[&str]) -> Reply {
    let [file] = args else {
        return Err(usage("save"));
    };
    let file = std::path::Path::new(file);
    crate::saves::game_menu::save_as(world, file)
        .map(|()| format!("saved {}", file.display()))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// The objectives a side holds, in the order they show, each with where it
/// stands.
pub(crate) fn objectives(world: &World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let player = match args {
        [] => playing(world)?,
        [word] => kingdom(sim, word)?,
        _ => return Err(usage("objectives")),
    };
    let held = sim.objectives.get(&player).map_or(&[][..], |o| &o.0);
    let lines: Vec<String> = (held.iter())
        .map(|o| {
            let standing = match o.standing {
                tgsim::Standing::Active => "active",
                tgsim::Standing::Completed => "completed",
                tgsim::Standing::Failed => "failed",
            };
            let kind = if o.primary { "" } else { ", secondary" };
            format!("{} {standing}{kind}: {}", o.name, o.text)
        })
        .collect();
    Ok(match lines.is_empty() {
        true => "no objectives".into(),
        false => lines.join("\n"),
    })
}

/// The money a side has, its experience if it has a faction, then each
/// resource's net per minute, as its resource bar shows them; for the side
/// played, then the same after what the hovered button buys, as the
/// preview bar shows it.
/// What a kingdom has: money, each resource's net a minute, experience
/// for special operations if it gathers any, and the same after what the
/// button hovered buys.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Resources {
    #[serde(flatten)]
    pub(crate) economy: Economy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) experience: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) after: Option<Economy>,
}

/// Money, and each resource's net a minute, by its id.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Economy {
    pub(crate) money: f32,
    pub(crate) net: Vec<Net>,
}

/// What a resource gains, or loses, a minute.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Net {
    pub(crate) resource: String,
    pub(crate) per_minute: f32,
}

impl Economy {
    fn of(stockpile: f32, balance: &tgsim::Balance) -> Economy {
        let net = balance.net.iter().map(|(id, net)| Net {
            resource: id.to_string(),
            per_minute: net,
        });
        Economy {
            money: stockpile,
            net: net.collect(),
        }
    }

    fn lines(&self, prefix: &str) -> String {
        let mut said = format!("{prefix}money {:.0}", self.money);
        for Net {
            resource,
            per_minute,
        } in &self.net
        {
            said += &format!("\n{prefix}{resource} {per_minute:+.0} a minute");
        }
        said
    }
}

impl Resources {
    /// What `player` has, with what the hovered button would leave only
    /// for the kingdom played.
    pub(crate) fn of(world: &World, player: u32) -> Resources {
        let sim = &world.resource::<Sim>().0;
        let preview = world.get_resource::<crate::resource_bar::Preview>();
        let after = preview.filter(|_| playing(world).ok() == Some(player));
        Resources {
            economy: Economy::of(sim.stockpile(player), &sim.balance(player)),
            experience: sim.experience(player),
            after: (after.and_then(|p| p.after(sim, player)))
                .map(|(stockpile, balance)| Economy::of(stockpile, &balance)),
        }
    }

    pub(crate) fn text(&self) -> String {
        let mut said = self.economy.lines("");
        if let Some(experience) = self.experience {
            said += &format!("\nexperience {experience:.0}");
        }
        if let Some(after) = &self.after {
            said += &format!("\n{}", after.lines("after "));
        }
        said
    }
}

pub(crate) fn resources(world: &World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let player = match args {
        [] => playing(world)?,
        [word] => kingdom(sim, word)?,
        _ => return Err(usage("resources")),
    };
    Ok(Resources::of(world, player).text())
}

pub(super) fn settlements(sim: &tgsim::World) -> String {
    let lines = sim.settlements.iter().enumerate().map(|(s, settlement)| {
        let centre = match sim.centre_of(s) {
            Some(b) => {
                let b = &sim.buildings[b];
                let [x, y] = b.position;
                format!("centre {} {} at {x:.0} {y:.0}", b.template, b.id)
            }
            None => "no centre".into(),
        };
        let (template, id, owner) = (&settlement.template, settlement.id, settlement.owner);
        format!("{template} {id} of kingdom {owner}: {centre}")
    });
    let lines: Vec<String> = lines.collect();
    match lines.is_empty() {
        true => "no settlements".into(),
        false => lines.join("\n"),
    }
}

/// The map's triggers, a line each saying where it stands; or given one's
/// id, that line and then its events, conditions and effects.
pub(crate) fn triggers(sim: &tgsim::World, args: &[&str]) -> Result<String, String> {
    let triggers = &sim.triggers;
    let line = |t: usize| {
        let (trigger, switch) = (&triggers.list()[t], &triggers.switches[t]);
        let mut flags = vec![if switch.active { "active" } else { "inactive" }.to_string()];
        if trigger.repeats {
            flags.push("repeats".into());
        }
        if let Some(at) = switch.last_ran {
            flags.push(match switch.runs {
                1 => format!("ran once at {at:.1}"),
                n => format!("ran {n} times, last at {at:.1}"),
            });
        }
        format!("{} {}: {}", trigger.id, trigger.name, flags.join(", "))
    };
    match args {
        [] if triggers.list().is_empty() => Ok("the map has no triggers".into()),
        [] => Ok((0..triggers.list().len())
            .map(line)
            .collect::<Vec<_>>()
            .join("\n")),
        [id] => {
            let id = read_id(id)?;
            let t = (triggers.list().iter())
                .position(|t| t.id == id)
                .ok_or_else(|| format!("no trigger {}", id))?;
            let body = triggers.list()[t].lines().map(|l| format!("  {l}"));
            Ok(std::iter::once(line(t))
                .chain(body)
                .collect::<Vec<_>>()
                .join("\n"))
        }
        _ => Err("triggers [id]".into()),
    }
}

/// The buildings and organizations still on the map, of the kingdoms and
/// templates `args` name, if any: a word is a kingdom where it names one,
/// else a template.
pub(crate) fn objects(sim: &tgsim::World, args: &[&str]) -> String {
    let lines = listed(sim, args);
    match lines.is_empty() {
        true => "nothing on the map".into(),
        false => lines.join("\n"),
    }
}

/// Where to point at the thing `word` names, by id or by template, for a
/// click on it to land on it: a building's place, or for an organization
/// the place of its member nearest its centre. Of several with a template,
/// one of `player`'s.
pub(crate) fn thing_at(
    sim: &tgsim::World,
    player: Option<u32>,
    word: &str,
) -> Result<[f32; 2], String> {
    let found = first_named(sim, player, word);
    found
        .map(|piece| match piece {
            tgsim::Piece::Building(b) => sim.buildings[b].position,
            tgsim::Piece::Organization(r) => {
                let centre = sim.centre(r);
                let away = |u: &usize| {
                    let [x, y] = sim.units[*u].position;
                    (x - centre[0]).powi(2) + (y - centre[1]).powi(2)
                };
                let nearest = sim.survivors(r).min_by(|a, b| away(a).total_cmp(&away(b)));
                nearest.map_or(centre, |u| sim.units[u].position)
            }
        })
        .ok_or_else(|| format!("nothing on the map is {word}"))
}

/// The building or organization `word` names, by id or template: of those
/// it names, buildings before organizations, the first of `player`'s, else
/// the first.
pub(crate) fn first_named(
    sim: &tgsim::World,
    player: Option<u32>,
    word: &str,
) -> Option<tgsim::Piece> {
    let id: Option<u32> = read_id(word).ok();
    let named = |thing_id: u32, template: &str| match id {
        Some(id) => thing_id == id,
        None => template.eq_ignore_ascii_case(word),
    };
    let buildings = (0..sim.buildings.len())
        .filter(|&b| !sim.buildings[b].gone())
        .filter(|&b| named(sim.buildings[b].id, sim.buildings[b].template.as_str()))
        .map(|b| (sim.buildings[b].owner, tgsim::Piece::Building(b)));
    let organizations = (0..sim.organizations.len())
        .filter(|&r| !sim.destroyed(r))
        .filter(|&r| {
            named(
                sim.organizations[r].id,
                sim.organizations[r].template.as_str(),
            )
        })
        .map(|r| (sim.organizations[r].owner, tgsim::Piece::Organization(r)));
    let found: Vec<(u32, tgsim::Piece)> = buildings.chain(organizations).collect();
    let own = found.iter().find(|(owner, _)| Some(*owner) == player);
    own.or(found.first()).map(|&(_, piece)| piece)
}

/// [`objects`]' lines.
fn listed(sim: &tgsim::World, args: &[&str]) -> Vec<String> {
    let (mut kingdoms, mut templates) = (Vec::new(), Vec::new());
    for word in args {
        match kingdom(sim, word) {
            Ok(id) => kingdoms.push(id),
            Err(_) => templates.push(word.to_ascii_lowercase()),
        }
    }
    let wanted = |owner: u32, template: &str| {
        (kingdoms.is_empty() || kingdoms.contains(&owner))
            && (templates.is_empty() || templates.contains(&template.to_ascii_lowercase()))
    };
    let line = |kind: &str, template: &str, id: u32, owner: u32, [x, y]: [f32; 2]| {
        format!(
            "{kind} {template} {} of kingdom {} at {x:.0} {y:.0}",
            id, owner
        )
    };
    let buildings = (sim.buildings.iter())
        .filter(|b| !b.gone() && wanted(b.owner, b.template.as_str()))
        .map(|b| line("building", b.template.as_str(), b.id, b.owner, b.position));
    let organizations = (0..sim.organizations.len())
        .filter(|&r| !sim.destroyed(r))
        .filter(|&r| {
            wanted(
                sim.organizations[r].owner,
                sim.organizations[r].template.as_str(),
            )
        })
        .map(|r| {
            let o = &sim.organizations[r];
            let line = line(
                "organization",
                o.template.as_str(),
                o.id,
                o.owner,
                sim.centre(r),
            );
            match sim.survivors(r).any(|u| sim.units[u].moving()) {
                true => line + ", moving",
                false => line,
            }
        });
    let flares = (sim.flares.iter())
        .filter(|f| wanted(f.owner, f.template.as_str()))
        .map(|f| {
            line(
                "flare",
                f.template.as_str(),
                f.id,
                f.owner,
                sim.flare_position(f),
            )
        });
    buildings.chain(organizations).chain(flares).collect()
}

/// The units standing where they'd have no room were the match saved and
/// loaded: off the map or over ground closed to them. Nothing standing on
/// the map keeps a unit out ([objects#units-load-past-things]).
///
/// [objects#units-load-past-things]: ../../../../docs/spec/objects.toml
pub(crate) fn stranded(sim: &tgsim::World) -> String {
    let lines: Vec<String> = (sim.stranded().into_iter())
        .filter_map(|(u, blocker)| {
            let tgsim::Blocker::Ground(t) = blocker else {
                return None;
            };
            let unit = &sim.units[u];
            let o = &sim.organizations[unit.organization];
            let [x, y] = unit.position;
            let (template, id) = (unit.template.as_str(), unit.id);
            Some(format!(
                "unit {template} {} of organization {} at {x:.1} {y:.1}: ground at tile {} {}",
                id, o.id, t.x, t.y
            ))
        })
        .collect();
    match lines.is_empty() {
        true => "no unit stranded".into(),
        false => lines.join("\n"),
    }
}

/// Has a kingdom win or lose the match, as a map's triggers can.
pub(crate) fn decide(world: &mut World, args: &[&str], won: bool) -> Reply {
    let [word] = args else {
        return Err(usage(if won { "missionwon" } else { "missionlost" }));
    };
    let id = kingdom(&world.resource::<Sim>().0, word)?;
    act(
        world,
        match won {
            true => Action::Win(id),
            false => Action::Lose(id),
        },
    )?;
    Ok(outcome(&world.resource::<Sim>().0))
}

pub(super) fn placement_kingdom(world: &mut World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let current = world
        .resource::<Console>()
        .placement
        .or(world.resource::<Local>().0);
    match args {
        [] => Ok(kingdoms(sim, current)),
        [word] => {
            let id = kingdom(sim, word)?;
            world.resource_mut::<Console>().placement = Some(id);
            Ok(String::new())
        }
        _ => Err(usage("placementkingdom")),
    }
}

pub(super) fn player_kingdom(world: &mut World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    match args {
        [] => Ok(kingdoms(sim, world.resource::<Local>().0)),
        [word] => {
            let id = kingdom(sim, word)?;
            world.resource_mut::<Local>().0 = Some(id);
            if let Some(mut lineup) = world.get_resource_mut::<Lineup>() {
                lineup.seat(Some(id));
            }
            (world.resource_mut::<Selection>()).retain_organizations(|_| false);
            Ok(String::new())
        }
        _ => Err(usage("playerkingdom")),
    }
}

pub(crate) fn create(world: &mut World, args: &[&str]) -> Reply {
    let (template, at) = match args {
        [template] => (template, None),
        [template, x, y] => (template, Some((x, y))),
        _ => return Err(usage("create")),
    };
    let (focus, yaw) = {
        let cam = world
            .query::<&RtsCamera>()
            .single(world)
            .map_err(|_| "no camera")?;
        (map_point(cam.focus), cam.yaw)
    };
    let position = match at {
        Some((x, y)) => map_place(world, x, y)?,
        None => focus,
    };
    let owner = world
        .resource::<Console>()
        .placement
        .or(world.resource::<Local>().0)
        .ok_or("no placement kingdom; set one with placementkingdom")?;
    // Facing the way the camera looks, so it's seen from behind.
    let facing = [-yaw.sin(), yaw.cos()];
    // Only for what it says of a template that can't be raised.
    let raising = &world.resource::<Raising>().0;
    raising.raise(template, 0, owner, position, facing)?;
    let template = Id::from(*template);
    let before = world.resource::<Sim>().0.organizations.len();
    let raise = Action::Raise {
        template: template.clone(),
        owner,
        at: position,
        facing,
    };
    act(world, raise)?;
    let sim = &world.resource::<Sim>().0;
    let raised = sim.organizations.get(before..).and_then(<[_]>::last);
    let organization = raised.ok_or_else(|| format!("{template} can't be raised"))?;
    Ok(format!(
        "{} {} of {} units at {:.1} {:.1}",
        organization.template,
        organization.id,
        organization.units.len(),
        position[0],
        position[1]
    ))
}

/// Gives an organization an order at a place, marked as if clicked there.
pub(crate) fn order(world: &mut World, args: &[&str], aim: Aim) -> Reply {
    let targeted = matches!(aim, Aim::Attack | Aim::Bombard | Aim::Guard | Aim::Move);
    let (id, x, y) = match (args, targeted) {
        ([id, "object", other], true) => return after(world, id, other, aim),
        ([id, "map", x, y], true) | ([id, x, y], false) => (id, x, y),
        _ => {
            return Err(usage(match aim {
                Aim::Attack => "attack",
                Aim::Bombard => "bombard",
                Aim::Guard => "guard",
                Aim::Explore => "explore",
                _ => "move",
            }));
        }
    };
    let point = map_place(world, x, y)?;
    let sim = &world.resource::<Sim>().0;
    let (r, owner) = owned_organization(sim, id)?;
    let (organization, to) = (r, point);
    let command = match aim {
        Aim::Move => tgsim::Command::Move {
            organization,
            to,
            facing: None,
        },
        Aim::Attack => tgsim::Command::Attack { organization, to },
        Aim::Bombard => tgsim::Command::Bombard {
            organization,
            target: tgsim::Shelled::Place(to),
        },
        Aim::Run => tgsim::Command::Run {
            organization,
            to,
            facing: None,
        },
        Aim::Guard => tgsim::Command::Guard {
            organization,
            to,
            facing: None,
        },
        Aim::Explore => tgsim::Command::Explore { organization, to },
        Aim::Unpack => tgsim::Command::Unpack {
            organization,
            at: to,
            facing: crate::actions::UNPACK_FACING,
        },
        Aim::Repair => return Err(usage("repair")),
    };
    if sim.destroyed(r) {
        return Err(format!("organization {id} is destroyed"));
    }
    give(world, owner, command)?;
    Ok(String::new())
}

/// Sends an organization after an enemy organization, to bombard it, or to
/// guard or keep near another, both by their ids.
pub(crate) fn after(world: &mut World, id: &str, enemy: &str, aim: Aim) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let find = |id: &str| {
        sim.organizations
            .iter()
            .position(|r| read_id(id) == Ok(r.id))
            .ok_or_else(|| format!("no organization {id}"))
    };
    let (r, e) = (find(id)?, find(enemy)?);
    let owner = sim.organizations[r].owner;
    let command = match aim {
        Aim::Guard => tgsim::Command::GuardPiece {
            organization: r,
            piece: tgsim::Piece::Organization(e),
        },
        Aim::Move => tgsim::Command::MoveOnto {
            organization: r,
            piece: tgsim::Piece::Organization(e),
        },
        Aim::Bombard => tgsim::Command::Bombard {
            organization: r,
            target: tgsim::Shelled::Thing(tgsim::Piece::Organization(e)),
        },
        _ => tgsim::Command::Pursue {
            organization: r,
            enemy: tgsim::Piece::Organization(e),
            unit: None,
        },
    };
    give(world, owner, command)?;
    Ok(String::new())
}

pub(crate) fn select(world: &mut World, args: &[&str]) -> Reply {
    let said = selecting(world, args)?;
    if !args.is_empty() {
        // The match is told of a selection only by a later frame, which a
        // script's next line would otherwise run ahead of.
        world.resource_mut::<Console>().settling = super::SETTLE_FRAMES;
    }
    Ok(said)
}

/// What [`select`] says, having selected what `args` name.
fn selecting(world: &mut World, args: &[&str]) -> Reply {
    let sim = &world.resource::<Sim>().0;
    if args.is_empty() {
        let ids: Vec<String> = match *world.resource::<Selection>() {
            Selection::Nothing => return Ok("nothing selected".into()),
            Selection::Organizations(ref rs) => (rs.iter())
                .map(|&r| sim.organizations[r].id.to_string())
                .collect(),
            Selection::Building(b) => vec![sim.buildings[b].id.to_string()],
            Selection::Flare(id) => vec![id.to_string()],
        };
        return Ok(ids.join(" "));
    }
    let local = world.resource::<Local>().0;
    let scenery = world.resource::<crate::banners::Scenery>();
    // What the player can't see would only be let go of again.
    let fog = world.get_resource::<crate::fog::Fog>();
    // Lifting the fog shows everything only from the next frame.
    let lifted = fog.is_none_or(|f| f.lifted);
    let seen_building = |b| lifted || fog.is_some_and(|f| f.building(b) == crate::fog::Look::Shown);
    let seen_organization = |r| lifted || fog.is_some_and(|f| f.shows_organization(sim, r));
    if let [id] = args
        // A building packed up has handed its id to its truck.
        && let Some(b) = sim
            .buildings
            .iter()
            .position(|b| !b.gone() && read_id(id) == Ok(b.id))
    {
        if !sim.buildings[b].standing() || !seen_building(b) {
            return Err(format!("building {id} isn't standing in sight"));
        }
        *world.resource_mut::<Selection>() = Selection::Building(b);
        return Ok(String::new());
    }
    if let [id] = args
        && let Some(flare) = sim.flares.iter().find(|f| read_id(id) == Ok(f.id))
    {
        if local.is_some_and(|p| !sim.sees_flare(p, flare)) {
            return Err(format!("flare {id} isn't in sight"));
        }
        let id = flare.id;
        *world.resource_mut::<Selection>() = Selection::Flare(id);
        return Ok(String::new());
    }
    let mut ids: Vec<&str> = Vec::new();
    for id in args {
        if !ids.contains(id) {
            ids.push(id);
        }
    }
    if ids.len() > crate::object_display::MAX_SELECTED {
        return Err(format!(
            "takes up to {} organizations",
            crate::object_display::MAX_SELECTED
        ));
    }
    let picked = ids
        .iter()
        .map(|id| {
            let r = organization_by_id(sim, id)?;
            match !sim.destroyed(r) && !scenery.unpickable(sim, r) && seen_organization(r) {
                true => Ok(r),
                false => Err(format!("organization {id} can't be selected")),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Taken as a click and Shift-clicks would take them.
    let mut selection = Selection::Nothing;
    for &r in &picked {
        let rank = |t| crate::selection::rank(sim, local, t);
        selection.add(rank, crate::selection::Thing::Organization(r));
    }
    if selection.organizations() != picked {
        return Err(
            "organizations of sides standing differently can't be selected together".into(),
        );
    }
    *world.resource_mut::<Selection>() = selection;
    Ok(String::new())
}

pub(crate) fn commission(world: &mut World, args: &[&str]) -> Reply {
    let (template, to, hero) = match args {
        [template] => (template, None, None),
        [template, hero] => (template, None, Some(hero)),
        [template, x, y] => {
            let to = map_place(world, x, y)?;
            (template, Some(to), None)
        }
        _ => return Err(usage("commission")),
    };
    let player = playing(world)?;
    let hero = (hero.map(|h| held_hero(&world.resource::<Sim>().0, player, h))).transpose()?;
    if world.resource::<Selection>().building().is_none() {
        return deliver_from(world, player, template, to);
    }
    let b = selected_building(world)?;
    let raising = &world.resource::<Raising>().0;
    let hq = &world.resource::<Sim>().0.buildings[b].template;
    let listed = raising.list(hq.as_str()).iter().find(|&t| t == template);
    let template = listed.ok_or_else(|| format!("{hq} doesn't commission {template}"))?;
    let (building, template) = (b, template.clone());
    let sim = &world.resource::<Sim>().0;
    // Said when it's refused for it.
    let lacking = (sim.rules().raisable.get(&template)).map(|o| sim.lacks(player, b, o));
    let settlement = sim.settlement_of(b);
    let command = match (to, settlement) {
        (Some(to), _) => tgsim::Command::Deliver {
            building,
            template,
            to,
        },
        (None, Some(settlement)) => tgsim::Command::Recruit {
            settlement,
            template,
            hero,
        },
        (None, None) if hero.is_some() => return Err("only settlements recruit heroes".into()),
        (None, None) => tgsim::Command::Commission { building, template },
    };
    if let (Err(tgsim::Refused::Lacking), Some(l)) = (sim.check(player, &command), lacking) {
        let ids = l.structures.iter().chain(&l.properties).map(|i| i.as_str());
        return Err(format!(
            "refused: Lacking, for {}",
            ids.collect::<Vec<_>>().join(" ")
        ));
    }
    give(world, player, command)?;
    Ok(String::new())
}

/// Has each selected lone unit that recruits, such as a battleship,
/// deliver `template` to `to`.
fn deliver_from(world: &mut World, player: u32, template: &str, to: Option<[f32; 2]>) -> Reply {
    let sim = &world.resource::<Sim>().0;
    let selected = world.resource::<Selection>().organizations().to_vec();
    let recruiters: Vec<usize> = (selected.into_iter())
        .filter(|&r| sim.recruiting_unit(r).is_some())
        .collect();
    let Some(&last) = recruiters.last() else {
        return Err("no building or unit that recruits is selected".into());
    };
    let Some(to) = to else {
        return Err("a unit only delivers what it recruits, to x y".into());
    };
    let raising = &world.resource::<Raising>().0;
    let unit = &sim.units[sim.organizations[last].units[0]].template;
    let listed = raising.list(unit.as_str()).iter().find(|&t| t == template);
    let template = listed.ok_or_else(|| format!("{unit} doesn't commission {template}"))?;
    let template = template.clone();
    for organization in recruiters {
        let template = template.clone();
        let command = tgsim::Command::DeliverFrom {
            organization,
            template,
            to,
        };
        give(world, player, command)?;
    }
    Ok(String::new())
}

pub(super) fn use_faction_ability(world: &mut World, args: &[&str]) -> Reply {
    let [n, x, y] = args else {
        return Err(usage("usefactionability"));
    };
    let i: usize = n.parse().map_err(|_| usage("usefactionability"))?;
    let at = map_place(world, x, y)?;
    let player = playing(world)?;
    let sim = &world.resource::<Sim>().0;
    if sim.experience(player).is_none() {
        return Err("no faction leads this side".into());
    }
    let op = sim
        .special_op(player, i)
        .ok_or(format!("the faction has no operation {i}"))?;
    let given = sim.operation_aim(player, i, None, at);
    let at = given.ok_or(format!("{} isn't given on the ground", op.id))?;
    let operation = tgsim::Command::Operate {
        operation: i,
        at,
        on: None,
    };
    give(world, player, operation)?;
    Ok(String::new())
}

pub(crate) fn research(world: &mut World, args: &[&str]) -> Reply {
    let [technology] = args else {
        return Err(usage("research"));
    };
    let player = playing(world)?;
    let b = selected_building(world)?;
    let sim = &world.resource::<Sim>().0;
    let listed = (sim.research_list(b).iter()).find(|r| r.technology == *technology);
    let Some(item) = listed else {
        let template = &sim.buildings[b].template;
        return Err(format!("{template} doesn't research {technology}"));
    };
    let command = tgsim::Command::Research {
        building: b,
        technology: item.technology.clone(),
    };
    give(world, player, command)?;
    Ok(String::new())
}

/// Gives the selected building the order `order` makes for it.
pub(super) fn building_order(
    world: &mut World,
    args: &[&str],
    order: fn(usize) -> tgsim::Command,
) -> Reply {
    no_args(args)?;
    let player = playing(world)?;
    let b = selected_building(world)?;
    give(world, player, order(b))?;
    Ok(String::new())
}

pub(super) fn air_attack(world: &mut World, args: &[&str]) -> Reply {
    let player = playing(world)?;
    let base = selected_base(world)?;
    let (at, on) = match args {
        ["map", x, y] => (map_place(world, x, y)?, None),
        ["object", id] => {
            let sim = &world.resource::<Sim>().0;
            let piece = match organization_by_id(sim, id) {
                Ok(r) => tgsim::Piece::Organization(r),
                Err(_) => building_by_id(sim, id)
                    .map(tgsim::Piece::Building)
                    .ok_or_else(|| format!("nothing {id}"))?,
            };
            let at = match piece {
                tgsim::Piece::Organization(r) => sim.centre(r),
                tgsim::Piece::Building(b) => sim.buildings[b].position,
            };
            (at, Some(piece))
        }
        _ => return Err(usage("airattack")),
    };
    let attack = tgsim::Command::AirAttack { base, at, on };
    give(world, player, attack)?;
    Ok(String::new())
}

pub(super) fn air_recon(world: &mut World, args: &[&str]) -> Reply {
    let player = playing(world)?;
    let base = selected_base(world)?;
    let at = match args {
        [x, y] => map_place(world, x, y)?,
        _ => return Err(usage("airrecon")),
    };
    give(world, player, tgsim::Command::AirRecon { base, at })?;
    Ok(String::new())
}

pub(super) fn escort(world: &mut World, args: &[&str]) -> Reply {
    let on = match args {
        ["on"] => true,
        ["off"] => false,
        _ => return Err(usage("escort")),
    };
    let player = playing(world)?;
    let base = selected_base(world)?;
    give(world, player, tgsim::Command::Escort { base, on })?;
    Ok(String::new())
}

pub(crate) fn disband(world: &mut World, args: &[&str]) -> Reply {
    let [id] = args else {
        return Err(usage("disband"));
    };
    let sim = &world.resource::<Sim>().0;
    let (organization, owner) = owned_organization(sim, id)?;
    give(world, owner, tgsim::Command::Disband { organization })?;
    Ok(String::new())
}

pub(crate) fn attach(world: &mut World, args: &[&str], attach: bool) -> Reply {
    let [id] = args else {
        return Err(usage(if attach { "attach" } else { "detach" }));
    };
    let sim = &world.resource::<Sim>().0;
    let (organization, owner) = owned_organization(sim, id)?;
    let command = match attach {
        true => tgsim::Command::Attach { organization },
        false => tgsim::Command::Detach { organization },
    };
    give(world, owner, command)?;
    Ok(String::new())
}

pub(super) fn attach_hero(world: &mut World, args: &[&str]) -> Reply {
    let [id, hero] = args else {
        return Err(usage("attachhero"));
    };
    let sim = &world.resource::<Sim>().0;
    let (organization, owner) = owned_organization(sim, id)?;
    let hero = held_hero(sim, owner, hero)?;
    give(
        world,
        owner,
        tgsim::Command::AttachHero { organization, hero },
    )?;
    Ok(String::new())
}

pub(super) fn detach_hero(world: &mut World, args: &[&str]) -> Reply {
    let [id] = args else {
        return Err(usage("detachhero"));
    };
    let sim = &world.resource::<Sim>().0;
    let (organization, owner) = owned_organization(sim, id)?;
    give(world, owner, tgsim::Command::DetachHero { organization })?;
    Ok(String::new())
}

/// The hero in `player`'s pool named `word`, ignoring case.
fn held_hero(sim: &tgsim::World, player: u32, word: &str) -> Result<Id, String> {
    (sim.heroes(player).iter())
        .map(|h| &h.hero)
        .find(|&h| *h == word)
        .cloned()
        .ok_or_else(|| format!("kingdom {player} holds no hero {word}"))
}

pub(crate) fn unpack(world: &mut World, args: &[&str]) -> Reply {
    let (x, y, facing) = match args {
        [x, y] => (x, y, crate::actions::UNPACK_FACING),
        [x, y, degrees] => {
            let a = number(degrees)?.to_radians();
            (x, y, [a.cos(), a.sin()])
        }
        _ => return Err(usage("unpack")),
    };
    let point = map_place(world, x, y)?;
    let player = playing(world)?;
    let &[r] = world.resource::<Selection>().organizations() else {
        return Err("select one packed building".into());
    };
    // As aiming does: the order itself doesn't test the place.
    let sim = &world.resource::<Sim>().0;
    if let Some(u) = &sim.organizations[r].unpacks
        && !sim.room_to_aim_unpack(player, u, point, facing)
    {
        return Err("no room to unpack there".into());
    }
    let command = tgsim::Command::Unpack {
        organization: r,
        at: point,
        facing,
    };
    give(world, player, command)?;
    Ok(format!("unpacking at {:.1} {:.1}", point[0], point[1]))
}

pub(crate) fn build(world: &mut World, args: &[&str]) -> Reply {
    let (id, template, x, y, facing) = match args {
        [id, template, x, y] => (id, template, x, y, crate::actions::UNPACK_FACING),
        [id, template, x, y, degrees] => {
            let a = number(degrees)?.to_radians();
            (id, template, x, y, [a.cos(), a.sin()])
        }
        _ => return Err(usage("build")),
    };
    let at = map_place(world, x, y)?;
    let sim = &world.resource::<Sim>().0;
    let (organization, owner) = owned_organization(sim, id)?;
    let template = tgdata::Id::from(*template);
    // As aiming does: the order itself doesn't test the place.
    if !sim.room_to_build(owner, &template, at, facing) {
        return Err(format!("no room for {template} there"));
    }
    let command = tgsim::Command::Build {
        organization,
        template,
        at,
        facing,
    };
    give(world, owner, command)?;
    Ok(format!("building at {:.0} {:.0}", at[0], at[1]))
}

pub(crate) fn repair(world: &mut World, args: &[&str]) -> Reply {
    let [id, building] = args else {
        return Err(usage("repair"));
    };
    let sim = &world.resource::<Sim>().0;
    let (organization, owner) = owned_organization(sim, id)?;
    let b = building_by_id(sim, building).ok_or_else(|| format!("no building {building}"))?;
    let piece = tgsim::Piece::Building(b);
    // As aiming does: a site isn't taken, though the order would be.
    if crate::commanding::site(sim, piece) {
        return Err(format!("building {building} is a site"));
    }
    give(
        world,
        owner,
        tgsim::Command::Repair {
            organization,
            piece,
        },
    )?;
    Ok(String::new())
}

/// Tells a thing to use one of its performer's abilities on another,
/// once, as a map's script can. Whether it can is the match's to judge,
/// as for the script's command, so it's sent whatever the ids name.
pub(super) fn tell_ability(world: &mut World, args: &[&str]) -> Reply {
    scripting(world)?;
    let [thing, ability, target] = args else {
        return Err(usage("ability"));
    };
    let (Ok(thing), Ok(target)) = (read_id(thing), read_id(target)) else {
        return Err(usage("ability"));
    };
    let player = playing(world)?;
    let command = tgsim::Command::Ability {
        thing,
        ability: Id::from(*ability),
        target,
    };
    give(world, player, command)?;
    Ok(String::new())
}

/// Why a developer's script command can't be given here, if it can't: as
/// the original's, only with the `DevMode` setting on, and in a match
/// another machine shares only by a player whose name starts with `%`.
pub(super) fn scripting(world: &World) -> Result<(), String> {
    if !world.get_resource::<crate::DevMode>().is_some_and(|d| d.0) {
        return Err("only with DevMode on".into());
    }
    let shared = world
        .get_resource::<Orders>()
        .is_some_and(Orders::multiplayer);
    let name = world.get_resource::<crate::Nickname>();
    if shared && !name.is_some_and(|n| n.0.starts_with('%')) {
        return Err("only for a player whose name starts with % in a match others share".into());
    }
    Ok(())
}

/// The organization with object id `id`, by index.
fn organization_by_id(sim: &tgsim::World, id: &str) -> Result<usize, String> {
    (sim.organizations.iter())
        .position(|r| read_id(id) == Ok(r.id))
        .ok_or_else(|| format!("no organization {id}"))
}

/// The organization with object id `id`, by index, and the side that owns
/// it.
fn owned_organization(sim: &tgsim::World, id: &str) -> Result<(usize, u32), String> {
    let r = organization_by_id(sim, id)?;
    Ok((r, sim.organizations[r].owner))
}

/// The standing building with object id `id`, by index.
fn building_by_id(sim: &tgsim::World, id: &str) -> Option<usize> {
    (sim.buildings.iter()).position(|b| !b.gone() && read_id(id) == Ok(b.id))
}

/// The side the console plays.
fn playing(world: &World) -> Result<u32, String> {
    (world.resource::<Local>().0).ok_or_else(|| "nobody to play".into())
}

/// The place on the map at `x`, `y` as typed.
fn map_place(world: &World, x: &str, y: &str) -> Result<[f32; 2], String> {
    place(&world.resource::<Loaded>().map.ground, x, y)
}

fn selected_building(world: &World) -> Result<usize, String> {
    (world.resource::<Selection>().building()).ok_or_else(|| "no building selected".into())
}

/// What keeps aircraft that's selected: the selected building, or else
/// the first unit of the selection with a stock of aircraft, a carrier.
fn selected_base(world: &World) -> Result<tgsim::Target, String> {
    let selection = world.resource::<Selection>();
    if let Some(b) = selection.building() {
        return Ok(tgsim::Target::Building(b));
    }
    let sim = &world.resource::<Sim>().0;
    (selection.organizations().iter())
        .flat_map(|&r| sim.organizations[r].units.iter().copied())
        .map(tgsim::Target::Unit)
        .find(|&t| sim.airfield(t).is_some())
        .ok_or_else(|| "no airfield or carrier selected".into())
}

/// What's said of a cheat tried in a match hosted elsewhere.
const HOSTED_HERE: &str = "only in a match hosted here";

/// Why the match's host wouldn't carry out `action` if asked from here,
/// if it wouldn't.
pub(super) fn barred(orders: &Orders, action: &Action) -> Result<(), String> {
    if orders.may(action) {
        return Ok(());
    }
    let watching = "the match's host takes nothing from those who only watch";
    Err(match (orders.players(), action) {
        _ if orders.gone() => "the match's host has gone".into(),
        _ if orders.waiting() => "the match's host has yet to begin it".into(),
        (Some([]), Action::Order { .. } | Action::Pause(_) | Action::Speed(_)) => watching.into(),
        (Some(players), Action::Order { .. }) => {
            let ids: Vec<String> = players.iter().map(u32::to_string).collect();
            let ids = ids.join(", ");
            format!("the match's host takes only the orders of kingdom {ids} from here")
        }
        _ => HOSTED_HERE.into(),
    })
}

/// Has the match do `action` at once, so that what follows finds it done,
/// which only a match hosted here does for what's outside its rules.
pub(crate) fn act(world: &mut World, action: Action) -> Result<(), String> {
    world.resource_scope(|world, mut orders: Mut<Orders>| {
        barred(&orders, &action)?;
        orders.act(action);
        crate::ticking::log_refused(orders.carry_out(&mut world.resource_mut::<Sim>().0));
        Ok(())
    })
}

/// Queues `command` from `player` for the next tick, as a click would.
pub(crate) fn give(world: &mut World, player: u32, command: tgsim::Command) -> Result<(), String> {
    world.resource_scope(|world, mut orders: Mut<Orders>| {
        let sim = &world.resource::<Sim>().0;
        let refused = |e| format!("refused: {e:?}");
        sim.check(player, &command).map_err(refused)?;
        let action = Action::Order { player, command };
        barred(&orders, &action)?;
        orders.act(action);
        Ok(())
    })
}

pub(super) fn advance(world: &mut World, args: &[&str]) -> Reply {
    let [seconds] = args else {
        return Err(usage("advance"));
    };
    let at = play_for(world, number(seconds)?)?;
    Ok(format!("at {at:.3}"))
}

/// Plays the game on at once for `seconds` of game time, however far the
/// match's speed has each step go, answering with the game time reached.
pub(super) fn play_for(world: &mut World, seconds: f32) -> Result<f32, String> {
    if !(0.0..=600.0).contains(&seconds) {
        return Err("takes 0 to 600 seconds".into());
    }
    let mut orders = world.remove_resource::<Orders>().ok_or("no match")?;
    let mut selection = world.resource::<Selection>().clone();
    let mut watch = world.remove_resource::<super::watch::Watch>();
    let sim = &mut world.resource_mut::<Sim>().0;
    let until = sim.time + seconds - sim.step() / 2.0;
    while sim.time < until {
        let steps = sim.steps;
        crate::ticking::step_world(sim, &mut orders, &mut selection);
        // A host elsewhere that's sent no step holds it.
        if sim.steps == steps {
            break;
        }
        if let Some(watch) = &mut watch {
            watch.look(sim);
        }
    }
    if let Some(watch) = watch {
        world.insert_resource(watch);
    }
    world.insert_resource(orders);
    world.resource_mut::<Selection>().set_if_neq(selection);
    // A frame for the screen to catch up with the ticks, such as camera
    // moves they made, before a camera verb after it.
    if let Some(mut console) = world.get_resource_mut::<super::Console>() {
        console.settling = 1;
    }
    Ok(world.resource::<Sim>().0.time)
}

pub(super) fn destroy_selected(world: &mut World, args: &[&str]) -> Reply {
    no_args(args)?;
    let selected = world.resource::<Selection>().organizations().to_vec();
    if selected.is_empty() {
        return Err("nothing selected".into());
    }
    for r in selected {
        act(world, Action::Destroy(r))?;
    }
    world.resource_mut::<Selection>().clear();
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_lists_where_each_stands_and_shows_one_in_full() {
        use tgmap::triggers::{Element, Trigger};
        let mut sim = crate::orders::testing::fresh();
        assert_eq!(triggers(&sim, &[]).unwrap(), "the map has no triggers");
        let trigger = |id, name: &str, effects| Trigger {
            id,
            all_conditions: true,
            active: true,
            repeats: false,
            activation_time: 0.0,
            name: name.into(),
            comment: String::new(),
            next_element: 0,
            events: Vec::new(),
            conditions: Vec::new(),
            effects,
        };
        let init = Element {
            version: 4,
            name: "map_init".into(),
            id: 0,
            parameters: Vec::new(),
        };
        let map = tgmap::Triggers {
            version: 5,
            next_id: 9,
            triggers: vec![
                trigger(7, "Start", vec![init]),
                trigger(8, "Later", Vec::new()),
            ],
            variables: Vec::new(),
            legacy: None,
            unused_strings: Some(Vec::new()),
        };
        sim.triggers = tgsim::Triggers::new(Some(&map));
        sim.triggers.switches[0].active = false;
        sim.triggers.switches[0].runs = 1;
        sim.triggers.switches[0].last_ran = Some(0.0625);
        assert_eq!(
            triggers(&sim, &[]).unwrap(),
            "7 Start: inactive, ran once at 0.1\n8 Later: active"
        );
        assert_eq!(
            triggers(&sim, &["7"]).unwrap(),
            "7 Start: inactive, ran once at 0.1\n  effect map_init()"
        );
        assert_eq!(triggers(&sim, &["6"]).unwrap_err(), "no trigger 6");
    }

    /// A match of [`crate::orders::testing::fresh`] played as player 1, with
    /// a trigger, 7, that runs every 5 seconds.
    fn playing_on() -> World {
        use tgmap::triggers::{Element, Parameter, Trigger, Value};
        let parameter = |kind: &str, source: &str, value| Parameter {
            kind: kind.into(),
            source: source.into(),
            set: true,
            value,
            text: None,
        };
        let after = Element {
            version: 4,
            name: "activation_time".into(),
            id: 0,
            parameters: vec![
                parameter("ma_compare", "mi_compare", Value::Int(3)),
                parameter("ma_value", "mi_int", Value::Int(5)),
            ],
        };
        let every = Trigger {
            id: 7,
            all_conditions: true,
            active: true,
            repeats: true,
            activation_time: 0.0,
            name: "Every".into(),
            comment: String::new(),
            next_element: 0,
            events: Vec::new(),
            conditions: vec![after],
            effects: Vec::new(),
        };
        let map = tgmap::Triggers {
            version: 5,
            next_id: 8,
            triggers: vec![every],
            variables: Vec::new(),
            legacy: None,
            unused_strings: Some(Vec::new()),
        };
        let mut sim = crate::orders::testing::fresh();
        sim.triggers = tgsim::Triggers::new(Some(&map));
        let mut world = World::new();
        world.insert_resource(Sim(sim));
        world.insert_resource(Orders::default());
        world.insert_resource(Selection::default());
        world.insert_resource(Local(Some(1)));
        world
    }

    #[test]
    fn advance_plays_on_and_says_when_it_has_got_to() {
        let mut world = playing_on();
        assert_eq!(advance(&mut world, &["5"]).unwrap(), "at 5.000");
        assert_eq!(advance(&mut world, &["0"]).unwrap(), "at 5.000");
        assert!(advance(&mut world, &["601"]).is_err());
        world.init_resource::<super::super::Console>();
        advance(&mut world, &["1"]).unwrap();
        let console = world.resource::<super::super::Console>();
        assert!(console.waiting(), "the next command waits a frame");
    }

    #[test]
    fn save_names_one_file_and_says_why_it_cant_write_it() {
        let world = playing_on();
        assert!(save(&world, &[]).is_err());
        assert!(save(&world, &["a.RSG", "b.RSG"]).is_err());
        let dir = std::env::temp_dir().join("tgclient-console-save");
        let file = dir.join("a.RSG");
        let said = save(&world, &[file.to_str().unwrap()]).unwrap_err();
        assert!(said.starts_with(&format!("{}: ", file.display())), "{said}");
        assert!(!file.exists());
    }

    #[test]
    fn objectives_lists_a_sides_objectives_and_where_each_stands() {
        let mut world = playing_on();
        assert_eq!(objectives(&world, &[]).unwrap(), "no objectives");
        let sim = &mut world.resource_mut::<Sim>().0;
        let held = sim.objectives.entry(1).or_default();
        held.give("land", "8. Land Infantry on the beach.", true, true);
        held.give("extra", "Bonus", false, true);
        held.settle("land", tgsim::Standing::Completed);
        assert_eq!(
            objectives(&world, &[]).unwrap(),
            "land completed: 8. Land Infantry on the beach.\nextra active, secondary: Bonus"
        );
        assert_eq!(objectives(&world, &["2"]).unwrap(), "no objectives");
    }

    #[test]
    fn resources_says_a_sides_money() {
        let mut world = playing_on();
        world.resource_mut::<Sim>().0.set_stockpile(1, 618.4);
        assert!(resources(&world, &[]).unwrap().starts_with("money 618"));
        assert!(resources(&world, &["2"]).unwrap().starts_with("money 0"));
        // What a hovered button buys is previewed for the side played.
        let build = crate::resource_bar::Previewed::Build("depot".into());
        world.insert_resource(crate::resource_bar::Preview(Some(build)));
        assert!(
            resources(&world, &[])
                .unwrap()
                .contains("\nafter money 618")
        );
        assert!(!resources(&world, &["2"]).unwrap().contains("after"));
    }

    #[test]
    fn objects_lists_what_a_kingdom_or_template_names() {
        let sim = crate::orders::testing::fresh();
        let all = objects(&sim, &[]);
        assert_eq!(
            all,
            "organization squad 1 of kingdom 1 at 10 10\norganization squad 3 of kingdom 2 at 10 20"
        );
        assert_eq!(
            objects(&sim, &["2"]),
            "organization squad 3 of kingdom 2 at 10 20"
        );
        assert_eq!(objects(&sim, &["SQUAD"]), all);
        assert_eq!(objects(&sim, &["3"]), "nothing on the map");
    }

    #[test]
    fn objects_says_which_organizations_are_moving() {
        let mut sim = crate::orders::testing::fresh();
        let command = tgsim::Command::Move {
            organization: 0,
            to: [40.0, 10.0],
            facing: None,
        };
        sim.apply(1, command).unwrap();
        for _ in 0..4 {
            sim.tick();
        }
        assert_eq!(
            objects(&sim, &["1"]).split(" at ").next(),
            Some("organization squad 1 of kingdom 1")
        );
        assert!(objects(&sim, &["1"]).ends_with(", moving"));
        assert!(!objects(&sim, &["2"]).ends_with(", moving"));
    }

    #[test]
    fn thing_at_finds_a_member_by_id_or_template_preferring_the_players() {
        let sim = crate::orders::testing::fresh();
        assert_eq!(thing_at(&sim, None, "3"), Ok([10.0, 20.0]));
        assert_eq!(thing_at(&sim, Some(2), "squad"), Ok([10.0, 20.0]));
        assert_eq!(thing_at(&sim, Some(1), "SQUAD"), Ok([10.0, 10.0]));
        assert!(thing_at(&sim, None, "tank").is_err());
    }

    #[test]
    fn stranded_lists_units_on_ground_they_cant_stand_on() {
        let mut sim = crate::orders::testing::fresh();
        assert_eq!(stranded(&sim), "no unit stranded");
        sim.units[0].shape = Some(tgdata::Shape::Circle { radius: 0.35 });
        let at = sim.units[0].position;
        sim.pathing.close(tgmap::Tile::at(at));
        let line = stranded(&sim);
        assert!(
            line.starts_with("unit ") && line.contains(": ground at tile 5 5"),
            "{line}"
        );
    }

    #[test]
    fn the_ability_command_needs_dev_mode_and_in_a_shared_match_a_percent_name() {
        let mut world = World::new();
        world.insert_resource(crate::Nickname("%Rowan".into()));
        assert!(scripting(&world).is_err());
        // The --dev flag isn't what lets it.
        world.insert_resource(crate::Dev(true));
        assert!(scripting(&world).is_err());
        world.insert_resource(crate::DevMode(true));
        assert_eq!(scripting(&world), Ok(()));
        let (_host, joined, _) = crate::orders::testing::joined(&[1]);
        world.insert_resource(joined);
        assert_eq!(scripting(&world), Ok(()));
        world.insert_resource(crate::Nickname("Rowan".into()));
        assert!(scripting(&world).is_err());
    }
}
