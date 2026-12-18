//! The `look` verb: what the screen tells the person playing, and nothing
//! the fog hides from them, in one reply whose sections always come in the
//! same order, a line for each thing, so two looks compare line by line.
//! The driving port sends the same as data, and what the screen says as
//! it says it.

use std::collections::HashMap;

use bevy::prelude::*;
use serde::Serialize;

use crate::fog::{Fog, Look as Shows};
use crate::messages::{About, MessageLog};
use crate::{Local, Orders, Selection, Sim};

use super::camera::View;
use super::interface::UiButton;
use super::play::Resources;
use super::verbs::no_args;
use super::{Remote, interface};

/// Heard lines kept for the next look, so a run that never looks doesn't
/// keep them all.
const KEPT: usize = 500;

/// What the screen has said, kept for the next look and to send the
/// driving port.
#[derive(Resource, Default)]
pub(crate) struct Said {
    /// Since the last look.
    heard: Vec<Heard>,
    /// Not yet sent the driving port.
    unsent: Vec<Heard>,
    /// The message log's next line not yet heard.
    next: u64,
    /// Where each objective stood when last heard, by its name.
    standings: HashMap<String, (tgsim::Standing, String)>,
}

impl Said {
    fn hear(&mut self, heard: Heard) {
        if self.heard.len() >= KEPT {
            self.heard.remove(0);
        }
        self.heard.push(heard.clone());
        self.unsent.push(heard);
    }
}

/// Something the screen said, and when, in game seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(crate) enum Heard {
    /// A line of the message log, with the id of what it's about, which
    /// clicking it in the log goes to.
    Message {
        at: f32,
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        about: Option<u32>,
        text: String,
    },
    /// A subtitle shown only in its own panel.
    Subtitle { at: f32, text: String },
    /// An objective that's come, or changed where it stands.
    Objective {
        at: f32,
        #[serde(flatten)]
        objective: Objective,
    },
}

impl Heard {
    /// Its line in `look`.
    fn line(&self) -> String {
        match self {
            Heard::Message {
                at,
                kind,
                about,
                text,
            } => {
                let about = about.map_or(String::new(), |id| format!(" about {id}"));
                format!("said {at:.1} message {kind}{about}: {text}")
            }
            Heard::Subtitle { at, text } => format!("said {at:.1} subtitle: {text}"),
            Heard::Objective { at, objective } => format!("said {at:.1} {}", objective.line()),
        }
    }
}

/// An objective of the side played.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Objective {
    pub(crate) name: String,
    /// active, completed or failed.
    pub(crate) standing: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) secondary: bool,
    pub(crate) text: String,
}

impl Objective {
    fn line(&self) -> String {
        let secondary = if self.secondary { " secondary" } else { "" };
        let Objective {
            name,
            standing,
            text,
            ..
        } = self;
        format!("objective {name} {standing}{secondary}: {text}")
    }
}

/// Hears the message log's new lines, as they're posted, and objectives
/// as they come and change, and sends the driving port what's been heard.
pub(crate) fn hear(
    mut said: ResMut<Said>,
    log: Option<Res<MessageLog>>,
    sim: Option<Res<Sim>>,
    local: Option<Res<Local>>,
    remote: Option<Res<Remote>>,
) {
    if let (Some(log), Some(sim)) = (&log, &sim) {
        let next = said.next;
        for line in log.lines.iter().filter(|l| l.serial >= next) {
            let about = line.place.and_then(|p| p.about);
            said.hear(heard(&sim.0, line.kind.as_str(), &line.text, about));
            said.next = line.serial + 1;
        }
    }
    if let (Some(sim), Some(player)) = (&sim, local.and_then(|l| l.0)) {
        let at = sim.0.time;
        for (standing, objective) in objectives(&sim.0, player) {
            let now = (standing, objective.text.clone());
            if said.standings.get(&objective.name) != Some(&now) {
                said.standings.insert(objective.name.clone(), now);
                said.hear(Heard::Objective { at, objective });
            }
        }
    }
    let unsent = std::mem::take(&mut said.unsent);
    if let Some(remote) = remote {
        for heard in unsent {
            remote.tell(&serde_json::to_string(&heard).expect("serializes"));
        }
    }
}

/// A message as `look` says it, with the id of what it's about.
fn heard(sim: &tgsim::World, kind: &str, text: &str, about: Option<About>) -> Heard {
    let about = about.map(|about| match about {
        About::Organization(r) => sim.organizations[r].id,
        About::Building(b) => sim.buildings[b].id,
    });
    Heard::Message {
        at: sim.time,
        kind: kind.to_lowercase(),
        about,
        text: text.to_string(),
    }
}

/// Hears a subtitle the screen shows only in its own panel.
pub(crate) fn subtitle(said: &mut Said, at: f32, text: &str) {
    said.hear(Heard::Subtitle {
        at,
        text: text.to_string(),
    });
}

/// What the screen tells the person playing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Look {
    pub(crate) time: f32,
    pub(crate) paused: bool,
    /// The kingdom played.
    pub(crate) kingdom: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) camera: Option<View>,
    pub(crate) resources: Resources,
    pub(crate) objectives: Vec<Objective>,
    /// What's been said since the last look, for the console, which can't
    /// be told as it's said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) said: Option<Vec<Heard>>,
    /// The ids of what's selected.
    pub(crate) selected: Vec<u32>,
    pub(crate) buttons: Vec<UiButton>,
    /// What the tooltip of what's under the pointer says: an action grid
    /// button's, or any other part's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tip: Option<Tooltip>,
    pub(crate) things: Vec<Thing>,
}

/// A tooltip's words: the button's name, what it does, rows such as its
/// cost, the lines under them and why it can't be pressed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Tooltip {
    pub(crate) title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) help: Option<String>,
    /// Each row as its label and amounts, such as `Cost: 300 Money`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) rows: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) why: Option<String>,
}

impl Tooltip {
    fn of(tip: &crate::actions::Tip) -> Tooltip {
        let title = &tip.title;
        let rows = tip.table.iter().map(|row| {
            let amounts: Vec<String> = (row.amounts.iter())
                .map(|q| format!("{} {}", q.number(), q.resource))
                .collect();
            format!(
                "{}: {}",
                row.label.trim_end_matches(':'),
                amounts.join(", ")
            )
        });
        Tooltip {
            title: format!("{}{}{}", title.before, title.key, title.after),
            help: tip.help.clone(),
            rows: rows.collect(),
            notes: tip.notes.clone(),
            why: tip.why.clone(),
        }
    }

    /// A hint's: its part's name, or else its first line, then its lines.
    fn hinted((name, mut lines): (Option<String>, Vec<String>)) -> Option<Tooltip> {
        let title = match name {
            Some(name) => name,
            None if lines.is_empty() => return None,
            None => lines.remove(0),
        };
        Some(Tooltip {
            title,
            help: None,
            rows: Vec::new(),
            notes: lines,
            why: None,
        })
    }

    fn lines(&self) -> impl Iterator<Item = String> + '_ {
        let said = [Some(&self.title), self.help.as_ref()]
            .into_iter()
            .flatten();
        let said = said.chain(&self.rows).chain(&self.notes);
        let why = self.why.iter().map(|why| format!("tip why: {why}"));
        said.map(|line| format!("tip {line}")).chain(why)
    }
}

impl Look {
    /// What the screen shows, and with `said`, what it's said since this
    /// was last asked with it; with `hidden`, what the fog hides too.
    pub(crate) fn of(world: &mut World, said: bool, hidden: bool) -> Result<Look, String> {
        let player = (world.resource::<Local>().0).ok_or("nobody to play")?;
        let time = world.resource::<Sim>().0.time;
        let paused = world.get_resource::<Orders>().is_some_and(Orders::pausing);
        let camera = super::camera::view(world);
        let resources = Resources::of(world, player);
        let objectives = objectives(&world.resource::<Sim>().0, player);
        let said = said.then(|| std::mem::take(&mut world.resource_mut::<Said>().heard));
        let selected = selected(world);
        let buttons = interface::ui(world).buttons;
        let grid = (world.get_resource::<crate::actions::Said>()).and_then(|said| said.0.clone());
        let tip = match grid {
            Some(tip) => Some(Tooltip::of(&tip)),
            None => (crate::ui::hinted_words(world))
                .or_else(|| Some((None, crate::ui::tooltip_words(world)?)))
                .and_then(Tooltip::hinted),
        };
        Ok(Look {
            time,
            paused,
            kingdom: player,
            camera,
            resources,
            objectives: objectives.into_iter().map(|(_, o)| o).collect(),
            said,
            selected,
            buttons,
            tip,
            things: things(world, hidden),
        })
    }

    pub(crate) fn text(&self) -> String {
        let paused = if self.paused { " paused" } else { "" };
        let mut lines = vec![
            format!("time {:.1}{paused}", self.time),
            format!("kingdom {}", self.kingdom),
        ];
        if let Some(View {
            at: [x, y],
            zoom,
            panning,
        }) = &self.camera
        {
            let panning = if *panning { ", panning" } else { "" };
            lines.push(format!("camera {x:.1} {y:.1}{panning} zoom {zoom:.2}"));
        }
        lines.extend(self.resources.text().lines().map(String::from));
        lines.extend(self.objectives.iter().map(Objective::line));
        lines.extend(self.said.iter().flatten().map(Heard::line));
        lines.push(match self.selected.is_empty() {
            true => "selected nothing".into(),
            false => {
                let ids: Vec<String> = self.selected.iter().map(u32::to_string).collect();
                format!("selected {}", ids.join(" "))
            }
        });
        lines.extend(self.buttons.iter().map(|b| format!("button {}", b.line())));
        lines.extend(self.tip.iter().flat_map(Tooltip::lines));
        lines.extend(self.things.iter().map(Thing::line));
        lines.join("\n")
    }
}

pub(crate) fn look(world: &mut World, args: &[&str]) -> Result<String, String> {
    no_args(args)?;
    Ok(Look::of(world, true, false)?.text())
}

/// The objectives the side played holds, in the order they show, each with
/// where it stands.
fn objectives(sim: &tgsim::World, player: u32) -> Vec<(tgsim::Standing, Objective)> {
    let held = sim.objectives.get(&player).map_or(&[][..], |o| &o.0);
    (held.iter())
        .map(|o| {
            let standing = match o.standing {
                tgsim::Standing::Active => "active",
                tgsim::Standing::Completed => "completed",
                tgsim::Standing::Failed => "failed",
            };
            let objective = Objective {
                name: o.name.clone(),
                standing,
                secondary: !o.primary,
                text: o.text.clone(),
            };
            (o.standing, objective)
        })
        .collect()
}

fn selected(world: &World) -> Vec<u32> {
    let sim = &world.resource::<Sim>().0;
    match *world.resource::<Selection>() {
        Selection::Nothing => Vec::new(),
        Selection::Organizations(ref rs) => rs.iter().map(|&r| sim.organizations[r].id).collect(),
        Selection::Building(b) => vec![sim.buildings[b].id],
        Selection::Flare(id) => vec![id],
    }
}

/// A building or organization the player knows of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Thing {
    /// mine, seen, known (as the fog shows it, last seen) or hidden.
    pub(crate) section: &'static str,
    /// building or organization.
    pub(crate) kind: &'static str,
    pub(crate) template: String,
    pub(crate) id: u32,
    pub(crate) kingdom: u32,
    pub(crate) at: [f32; 2],
    /// Of its members, for an organization.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) units: Option<usize>,
    /// As a share of its most, from 0 to 1.
    pub(crate) health: f32,
    pub(crate) moving: bool,
    /// When the fog last showed it as it is now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_seen: Option<f32>,
    /// ally, enemy or neutral, for another's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) relation: Option<&'static str>,
}

impl Thing {
    fn line(&self) -> String {
        let [x, y] = self.at;
        let mut line = format!(
            "{} {} {} {} of kingdom {} at {x:.0} {y:.0}",
            self.section, self.kind, self.template, self.id, self.kingdom
        );
        if let Some(units) = self.units {
            line += &format!(", {units} units");
        }
        line += &format!(", health {:.0}%", self.health * 100.0);
        if self.moving {
            line += ", moving";
        }
        if let Some(t) = self.last_seen {
            line += &format!(", last seen {t:.1}");
        }
        if let Some(relation) = self.relation {
            line += &format!(", {relation}");
        }
        line
    }
}

/// Whether the player knows of the thing with id `id`, as `look` lists it.
pub(crate) fn knows(world: &World, id: u32) -> bool {
    things(world, false).iter().any(|t| t.id == id)
}

/// Each building and organization the player knows of: theirs, then
/// others' in sight, then the buildings the fog shows as they were last
/// seen; and with `hidden`, the rest.
fn things(world: &World, hidden: bool) -> Vec<Thing> {
    let sim = &world.resource::<Sim>().0;
    let player = world.resource::<Local>().0;
    let fog = world.get_resource::<Fog>();
    let scenery = world.get_resource::<crate::banners::Scenery>();
    let relation = |owner: u32| match player.map(|p| sim.sides.relation(p, owner)) {
        Some(tgsim::Relation::Ally) => Some("ally"),
        Some(tgsim::Relation::Enemy) => Some("enemy"),
        Some(tgsim::Relation::Neutral) => Some("neutral"),
        _ => None,
    };
    let (mut mine, mut seen, mut known, mut unseen) = (vec![], vec![], vec![], vec![]);
    for (b, building) in sim.buildings.iter().enumerate() {
        let look = fog.map_or(Shows::Shown, |f| f.building(b));
        // The fog keeps a picture of what's gone until it's seen gone.
        if building.gone() && look != Shows::Remembered {
            continue;
        }
        let health = building.health / sim.building_max_health(b).max(f32::EPSILON);
        let thing = |section, health, owner: u32| Thing {
            section,
            kind: "building",
            template: building.template.to_string(),
            id: building.id,
            kingdom: owner,
            at: building.position,
            units: None,
            health,
            moving: false,
            last_seen: None,
            relation: relation(owner).filter(|_| section != "mine"),
        };
        match look {
            _ if Some(building.owner) == player => {
                mine.push(thing("mine", health, building.owner));
            }
            Shows::Shown => seen.push(thing("seen", health, building.owner)),
            Shows::Remembered => {
                let fog = fog.expect("a building's remembered only under the fog");
                let health = fog
                    .remembered_health(b)
                    .map_or(health, |(h, most)| h / most.max(f32::EPSILON));
                let owner = fog.owner(sim, b).unwrap_or(building.owner);
                known.push(Thing {
                    last_seen: fog.last_seen(b),
                    ..thing("known", health, owner)
                });
            }
            Shows::Hidden if hidden => unseen.push(thing("hidden", health, building.owner)),
            Shows::Hidden => {}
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
        let thing = |section| Thing {
            section,
            kind: "organization",
            template: o.template.to_string(),
            id: o.id,
            kingdom: o.owner,
            at: sim.centre(r),
            units: Some(survivors.len()),
            health,
            moving: survivors.iter().any(|&u| sim.units[u].moving()),
            last_seen: None,
            relation: relation(o.owner).filter(|_| section != "mine"),
        };
        let shows = fog.is_none_or(|f| f.shows_organization(sim, r));
        match () {
            _ if Some(o.owner) == player => mine.push(thing("mine")),
            _ if shows => seen.push(thing("seen")),
            _ if hidden => unseen.push(thing("hidden")),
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
    fn a_tooltip_says_its_rows_as_words() {
        let tip = crate::actions::Tip {
            title: crate::ui::Marked {
                before: "Supply ".into(),
                key: "T".into(),
                after: "ruck".into(),
            },
            table: vec![crate::actions::Row {
                label: "Cost:".into(),
                amounts: vec![crate::actions::Quantity {
                    glyph: None,
                    icon: None,
                    amount: 300.0,
                    sign: Default::default(),
                    resource: "Money".into(),
                }],
            }],
            notes: vec!["Resupplies regiments.".into()],
            ..Default::default()
        };
        let lines: Vec<String> = Tooltip::of(&tip).lines().collect();
        assert_eq!(
            lines,
            [
                "tip Supply Truck",
                "tip Cost: 300 Money",
                "tip Resupplies regiments."
            ]
        );
    }

    #[test]
    fn the_players_things_come_before_others_in_sight() {
        let lines: Vec<String> = things(&playing(), false).iter().map(Thing::line).collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("mine organization squad 1 of kingdom 1 at 10 10"));
        assert!(lines[1].starts_with("seen organization squad 3 of kingdom 2 at 10 20"));
    }

    #[test]
    fn an_objective_is_heard_as_it_comes_and_as_it_changes() {
        let mut app = App::new();
        app.insert_resource(Sim(crate::orders::testing::fresh()));
        app.insert_resource(Local(Some(1)));
        app.init_resource::<Said>();
        app.add_systems(Update, hear);
        let heard = |app: &mut App| {
            app.update();
            let said = &mut app.world_mut().resource_mut::<Said>().heard;
            std::mem::take(said)
                .iter()
                .map(Heard::line)
                .collect::<Vec<_>>()
        };
        let objectives = |app: &mut App, f: &dyn Fn(&mut tgsim::Objectives)| {
            let mut sim = app.world_mut().resource_mut::<Sim>();
            f(sim.0.objectives.entry(1).or_default());
        };
        objectives(&mut app, &|o| o.give("take", "Take the town", true, true));
        assert_eq!(
            heard(&mut app),
            ["said 0.0 objective take active: Take the town"]
        );
        assert!(heard(&mut app).is_empty());
        objectives(&mut app, &|o| {
            o.settle("take", tgsim::Standing::Completed);
        });
        assert_eq!(
            heard(&mut app),
            ["said 0.0 objective take completed: Take the town"]
        );
    }

    #[test]
    fn a_message_says_what_it_is_about() {
        let sim = crate::orders::testing::fresh();
        let message = heard(
            &sim,
            "COMPANY_RECRUITED",
            "Squad recruited",
            Some(About::Organization(0)),
        );
        assert_eq!(
            message.line(),
            "said 0.0 message company_recruited about 1: Squad recruited"
        );
        assert_eq!(
            serde_json::to_string(&message).unwrap(),
            r#"{"event":"message","at":0.0,"kind":"company_recruited","about":1,"text":"Squad recruited"}"#
        );
        assert_eq!(
            heard(&sim, "TUTORIAL", "Welcome", None).line(),
            "said 0.0 message tutorial: Welcome"
        );
    }

    #[test]
    fn what_was_said_is_said_once() {
        let mut world = playing();
        world.resource_mut::<Said>().hear(Heard::Subtitle {
            at: 5.0,
            text: "Welcome".into(),
        });
        let said = |world: &mut World| std::mem::take(&mut world.resource_mut::<Said>().heard);
        assert_eq!(said(&mut world).len(), 1);
        assert!(said(&mut world).is_empty());
    }
}
