//! Verbs for the match itself: its kingdoms and outcome, what's on the
//! map, and the orders given there.

use bevy::prelude::*;
use tgrender::camera::RtsCamera;
use tgrender::space::map_point;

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

/// How far a match has played, and its hash, which copies of a match
/// share while they've played out the same way.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Recorded {
    pub(crate) steps: u64,
    pub(crate) orders: usize,
    pub(crate) hash: String,
}

/// How far the match has played; given a file, keeps the match so far
/// there as a film, for tgserver to play again.
pub(crate) fn recorded(world: &World, file: Option<&str>) -> Result<Recorded, String> {
    let sim = &world.resource::<Sim>().0;
    let given = world.resource::<Orders>();
    let record = given.record();
    let orders = (record.given.iter())
        .filter(|g| matches!(g.action, Action::Order { .. }))
        .count();
    if let Some(file) = file {
        let film = tghost::Film {
            setup: given.setup().clone(),
            record: record.clone(),
        };
        film.write(std::path::Path::new(file))?;
    }
    Ok(Recorded {
        steps: sim.steps,
        orders,
        hash: format!("{:016x}", sim.hash()),
    })
}

pub(crate) fn record(world: &mut World, args: &[&str]) -> Reply {
    let file = match args {
        [] => None,
        [file] => Some(*file),
        _ => return Err(usage("record")),
    };
    let Recorded {
        steps,
        orders,
        hash,
    } = recorded(world, file)?;
    Ok(format!("{steps} steps, {orders} orders, hash {hash}"))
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

/// A trigger of the map, and where it stands.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Trigger {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) active: bool,
    pub(crate) repeats: bool,
    /// How many times it's run.
    pub(crate) runs: u32,
    /// The game time it last ran at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_ran: Option<f32>,
    /// Its events, conditions and effects, a line each, when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) lines: Option<Vec<String>>,
}

/// The map's triggers, or given one's id, that one with its events,
/// conditions and effects.
pub(crate) fn triggers(sim: &tgsim::World, id: Option<u32>) -> Result<Vec<Trigger>, String> {
    let triggers = &sim.triggers;
    let of = |t: usize, full: bool| {
        let (trigger, switch) = (&triggers.list()[t], &triggers.switches[t]);
        Trigger {
            id: trigger.id,
            name: trigger.name.clone(),
            active: switch.active,
            repeats: trigger.repeats,
            runs: switch.runs,
            last_ran: switch.last_ran,
            lines: full.then(|| trigger.lines().collect()),
        }
    };
    let all = 0..triggers.list().len();
    match id {
        None => Ok(all.map(|t| of(t, false)).collect()),
        Some(id) => {
            let t = (triggers.list().iter())
                .position(|t| t.id == id)
                .ok_or_else(|| format!("no trigger {id}"))?;
            Ok(vec![of(t, true)])
        }
    }
}

/// A building, organization or flare on the map, whether the player can
/// see it or not.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Object {
    /// building, organization or flare.
    pub(crate) kind: &'static str,
    pub(crate) template: String,
    pub(crate) id: u32,
    pub(crate) kingdom: u32,
    pub(crate) at: [f32; 2],
    /// Whether any of an organization's members is moving.
    pub(crate) moving: bool,
}

/// The buildings, organizations and flares still on the map.
pub(crate) fn objects(sim: &tgsim::World) -> Vec<Object> {
    let object = |kind, template: &tgdata::Id, id, kingdom, at| Object {
        kind,
        template: template.to_string(),
        id,
        kingdom,
        at,
        moving: false,
    };
    let buildings = (sim.buildings.iter())
        .filter(|b| !b.gone())
        .map(|b| object("building", &b.template, b.id, b.owner, b.position));
    let organizations = (0..sim.organizations.len())
        .filter(|&r| !sim.destroyed(r))
        .map(|r| {
            let o = &sim.organizations[r];
            Object {
                moving: sim.survivors(r).any(|u| sim.units[u].moving()),
                ..object("organization", &o.template, o.id, o.owner, sim.centre(r))
            }
        });
    let flares = (sim.flares.iter()).map(|f| {
        let at = sim.flare_position(f);
        object("flare", &f.template, f.id, f.owner, at)
    });
    buildings.chain(organizations).chain(flares).collect()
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
pub(crate) fn decide(world: &mut World, kingdom: u32, won: bool) -> Result<Outcome, String> {
    act(
        world,
        match won {
            true => Action::Win(kingdom),
            false => Action::Lose(kingdom),
        },
    )?;
    Ok(Outcome::of(&world.resource::<Sim>().0))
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
            play_as(world, id);
            Ok(String::new())
        }
        _ => Err(usage("playerkingdom")),
    }
}

/// Plays as the kingdom with id `kingdom` from here on, with nothing of
/// the last one's selected.
pub(crate) fn play_as(world: &mut World, kingdom: u32) {
    world.resource_mut::<Local>().0 = Some(kingdom);
    if let Some(mut lineup) = world.get_resource_mut::<Lineup>() {
        lineup.seat(Some(kingdom));
    }
    (world.resource_mut::<Selection>()).retain_organizations(|_| false);
}

pub(crate) fn create(world: &mut World, args: &[&str]) -> Reply {
    let (template, at) = match args {
        [template] => (template, None),
        [template, x, y] => (template, Some(map_place(world, x, y)?)),
        _ => return Err(usage("create")),
    };
    let owner = world.resource::<Console>().placement;
    Ok(raise(world, template, at, owner)?.text())
}

/// An organization [`raise`] raised.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(crate) struct Raised {
    pub(crate) template: String,
    pub(crate) id: u32,
    pub(crate) units: usize,
    pub(crate) at: [f32; 2],
}

impl Raised {
    fn text(&self) -> String {
        let [x, y] = self.at;
        format!(
            "{} {} of {} units at {x:.1} {y:.1}",
            self.template, self.id, self.units
        )
    }
}

/// Raises an organization of `template` at `at`, or where the camera
/// points, for `owner`, or the kingdom played, facing the way the camera
/// looks so it's seen from behind.
pub(crate) fn raise(
    world: &mut World,
    template: &str,
    at: Option<[f32; 2]>,
    owner: Option<u32>,
) -> Result<Raised, String> {
    let (focus, yaw) = {
        let cam = world
            .query::<&RtsCamera>()
            .single(world)
            .map_err(|_| "no camera")?;
        (map_point(cam.focus), cam.yaw)
    };
    let position = at.unwrap_or(focus);
    let owner = owner
        .or(world.resource::<Local>().0)
        .ok_or("nobody to raise it for")?;
    let facing = [-yaw.sin(), yaw.cos()];
    // Only for what it says of a template that can't be raised.
    let raising = &world.resource::<Raising>().0;
    raising.raise(template, 0, owner, position, facing)?;
    let template = Id::from(template);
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
    Ok(Raised {
        template: organization.template.to_string(),
        id: organization.id,
        units: organization.units.len(),
        at: position,
    })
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

/// The side the console plays.
fn playing(world: &World) -> Result<u32, String> {
    (world.resource::<Local>().0).ok_or_else(|| "nobody to play".into())
}

/// The place on the map at `x`, `y` as typed.
fn map_place(world: &World, x: &str, y: &str) -> Result<[f32; 2], String> {
    place(&world.resource::<Loaded>().map.ground, x, y)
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
        assert_eq!(triggers(&sim, None), Ok(Vec::new()));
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
        let listed = triggers(&sim, None).unwrap();
        let said: Vec<_> = (listed.iter())
            .map(|t| (t.id, t.name.as_str(), t.active, t.runs, t.last_ran))
            .collect();
        assert_eq!(
            said,
            [
                (7, "Start", false, 1, Some(0.0625)),
                (8, "Later", true, 0, None)
            ]
        );
        assert!(listed.iter().all(|t| t.lines.is_none()));
        let start = triggers(&sim, Some(7)).unwrap();
        assert_eq!(start.len(), 1);
        assert_eq!(start[0].lines, Some(vec!["effect map_init()".to_string()]));
        assert_eq!(triggers(&sim, Some(6)), Err("no trigger 6".into()));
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
    fn objects_lists_every_organization_and_whether_it_is_moving() {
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
        let listed: Vec<_> = (objects(&sim).into_iter())
            .map(|o| (o.kind, o.template, o.id, o.kingdom, o.moving))
            .collect();
        assert_eq!(
            listed,
            [
                ("organization", "squad".into(), 1, 1, true),
                ("organization", "squad".into(), 3, 2, false)
            ]
        );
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
