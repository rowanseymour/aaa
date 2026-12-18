//! The verbs the console knows, and carrying one out.

use bevy::prelude::*;

use crate::actions::Aim;
use crate::{Orders, Screen, Sim};

use super::camera::{camera, look_at, pitch, with_camera, yaw, zoom};
use super::interface::{
    ask, click, drag, game_pause, game_speed, hover, mouse, pointer, press, resolution, screenshot,
    set, skip_cutscene, slide, toggle_uvar, ui, ui_scale, ui_tint, wait,
};
use super::look::look;
use super::parse::{commands, kingdoms, listed_research, listed_templates, raisable, verb_names};
use super::play::{
    advance, air_attack, air_recon, attach, attach_hero, build, building_order, commission, create,
    decide, destroy_selected, detach_hero, disband, escort, heroes, objectives, objects, order,
    outcome, placement_kingdom, player_kingdom, record, repair, research, resources, save, select,
    settlements, stranded, sun, tell_ability, triggers, unpack, use_faction_ability,
};
use super::watch::{stuck, trace};
use super::world_war::world_war;
use super::{Console, MAX_DEPTH, Step};

/// A verb, the words it takes and what it does.
pub(crate) struct Verb {
    pub(crate) name: &'static str,
    pub(crate) args: &'static str,
    pub(crate) does: &'static str,
    /// Carries it out, given its words and how deep in files it's run.
    run: fn(&mut World, &[&str], usize) -> Reply,
    /// What tab offers for its first word, if anything.
    pub(crate) completes: Option<fn(&World) -> Vec<String>>,
    /// It's for developing the game, so runs only where [`developing`] lets it.
    pub(crate) dev: bool,
    /// It runs only during a match.
    pub(crate) in_match: bool,
    /// The original games have a command of this name, in their console.txt
    /// or their data files, though not always taking the same words.
    pub(crate) original: bool,
}

pub(super) const fn verb(
    name: &'static str,
    args: &'static str,
    does: &'static str,
    run: fn(&mut World, &[&str], usize) -> Reply,
) -> Verb {
    Verb {
        name,
        args,
        does,
        run,
        completes: None,
        dev: false,
        in_match: false,
        original: false,
    }
}

impl Verb {
    const fn dev(self) -> Verb {
        Verb { dev: true, ..self }
    }

    const fn original(self) -> Verb {
        Verb {
            original: true,
            ..self
        }
    }

    const fn completes(self, with: fn(&World) -> Vec<String>) -> Verb {
        Verb {
            completes: Some(with),
            ..self
        }
    }

    const fn in_match(self) -> Verb {
        Verb {
            in_match: true,
            ..self
        }
    }
}

pub(crate) const VERBS: &[Verb] = &[
    verb(
        "help",
        "[verb]",
        "lists the verbs, or says how to use one; also ?",
        |_, args, _| help(args),
    )
    .original()
    .completes(verb_names),
    verb(
        "echo",
        "text",
        "prints the text",
        |_, args, _| Ok(args.join(" ")),
    )
    .original(),
    verb(
        "exec",
        "file",
        "runs the commands in a file, a line at a time",
        exec,
    )
    .original(),
    verb(
        "quit",
        "",
        "ends the program",
        |world, _, _| {
            world.write_message(AppExit::Success);
            Ok(String::new())
        },
    )
    .original(),
    verb(
        "screenshot",
        "file.png",
        "saves what the window shows to a file, answering once it's written",
        |world, args, _| screenshot(world, args),
    )
    .original(),
    verb(
        "ui",
        "",
        "lists the ids of the buttons on screen that can be pressed, which are chosen, and why any dimmed are",
        |world, args, _| no_args(args).map(|_| ui(world)),
    ),
    verb(
        "click",
        "button [left | right]",
        "presses a button, by its id, with the left mouse button or the right; ui lists them",
        |world, args, _| click(world, args),
    ),
    verb(
        "drag",
        "from to",
        "drags a part of the interface onto another, by their ids, e.g. lobby.side1 (a lobby's first slot) onto lobby.team.team-2 (a team's header)",
        |world, args, _| drag(world, args),
    ),
    verb(
        "slide",
        "slider share",
        "moves a slider, by its id, e.g. random.terrain.1 (a random map's first terrain), from 0 at its start to 1 at its end",
        |world, args, _| slide(world, args),
    ),
    verb(
        "hover",
        "[button]",
        "holds the pointer over a button, or a part that says something when hovered, by its id, as the mouse would be; without one, takes it off",
        |world, args, _| hover(world, args),
    ),
    verb(
        "pointer",
        "[x y | thing | off]",
        "puts the cursor on the map at x y, in metres, or on a thing, by id or template (one of the player's first), in place of the window's; off gives it back; without, says where it is",
        |world, args, _| pointer(world, args),
    )
    .in_match(),
    verb(
        "mouse",
        "[shift-|ctrl-|alt-]left | right [x y | thing]",
        "clicks a mouse button, with those keys held, where the cursor is or on the map at x y or a thing, by id or template, looking at it if it's out of view; refuses a thing something else is over",
        |world, args, _| mouse(world, args),
    ),
    verb(
        "press",
        "key",
        "presses a key as a hotkey file writes it, e.g. esc, f1 or ctrl-s",
        |world, args, _| press(world, args),
    ),
    verb(
        "ask",
        "intent",
        "asks for what a hotkey file names, as its key would, e.g. ActorCommand stop",
        |world, args, _| ask(world, args),
    ),
    verb(
        "wait",
        "seconds",
        "lets that long go by before the next command",
        |world, args, _| wait(world, args),
    )
    .original(),
    verb(
        "skipcutscene",
        "",
        "hurries on the scripted scene playing, as Escape does, and lets it end before the next command",
        |world, args, _| skip_cutscene(world, args),
    )
    .in_match(),
    verb(
        "lookat",
        "[x y | thing]",
        "points the camera at a place on the map, in metres, or at a thing, by id or template; without one, says where it points, and whether the map's script is moving it",
        |world, args, _| look_at(world, args),
    )
    .original()
    .in_match(),
    verb(
        "camera",
        "x y [height] [pitch]",
        "points the camera at x y from a height above the ground in metres, looking a pitch in degrees down",
        |world, args, _| camera(world, args),
    )
    .original()
    .in_match(),
    verb(
        "zoom",
        "[0-1]",
        "zooms from 0, all the way out, to 1, all the way in; without a level, says it",
        |world, args, _| zoom(world, args),
    )
    .original()
    .in_match(),
    verb(
        "yaw",
        "[degrees]",
        "turns the camera to look that far counter-clockwise from the map's x axis; without, back to the game's",
        |world, args, _| yaw(world, args),
    )
    .original()
    .in_match(),
    verb(
        "pitch",
        "[degrees]",
        "tilts the camera that far down from level; without, back to the game's",
        |world, args, _| pitch(world, args),
    )
    .original()
    .in_match(),
    verb(
        "defaultangles",
        "",
        "puts the camera back to the game's own view",
        |world, args, _| no_args(args).and_then(|_| {
            with_camera(world, |cam, _| {
                cam.default_angles();
                Ok(String::new())
            })
        }),
    )
    .original()
    .in_match(),
    verb(
        "create",
        "template [x y]",
        "raises an organization for the placement kingdom where the camera points, or at x y, and says its id",
        |world, args, _| create(world, args),
    )
    .original()
    .dev()
    .in_match()
    .completes(raisable),
    verb(
        "placementkingdom",
        "[kingdom]",
        "sets, by name or id, who owns what create raises; without one, lists the kingdoms",
        |world, args, _| placement_kingdom(world, args),
    )
    .original()
    .dev()
    .in_match()
    .completes(kingdoms),
    verb(
        "playerkingdom",
        "[kingdom]",
        "plays as a kingdom, by name or id; without one, lists them",
        |world, args, _| player_kingdom(world, args),
    )
    .original()
    .dev()
    .in_match()
    .completes(kingdoms),
    verb(
        "outcome",
        "",
        "says whether the match is over, and how it's come out for each kingdom",
        |world, args, _| no_args(args).map(|_| outcome(&world.resource::<Sim>().0)),
    )
    .in_match(),
    verb(
        "missionwon",
        "kingdom",
        "has a kingdom, by name or id, win the match",
        |world, args, _| decide(world, args, true),
    )
    .dev()
    .in_match(),
    verb(
        "missionlost",
        "kingdom",
        "has a kingdom, by name or id, lose the match",
        |world, args, _| decide(world, args, false),
    )
    .dev()
    .in_match(),
    verb(
        "move",
        "organization (x y | other)",
        "sends an organization, by its id, to x y, or to keep near another organization, by its id",
        |world, args, _| order(world, args, Aim::Move),
    )
    .original()
    .in_match(),
    verb(
        "attack",
        "organization (x y | enemy)",
        "sends an organization, by its id, to x y in its combat formation, taking on enemies that come near on the way, or after an enemy organization, by its id",
        |world, args, _| order(world, args, Aim::Attack),
    )
    .original()
    .in_match(),
    verb(
        "bombard",
        "organization (x y | enemy)",
        "has an organization, by its id, shell x y or an enemy organization, by its id, with its bombarding weapons",
        |world, args, _| order(world, args, Aim::Bombard),
    )
    .original()
    .in_match(),
    verb(
        "guard",
        "organization (x y | other)",
        "posts an organization, by its id, at x y or beside another organization, by its id, to come back to after every fight",
        |world, args, _| order(world, args, Aim::Guard),
    )
    .original()
    .in_match(),
    verb(
        "explore",
        "organization x y",
        "has an organization, by its id, explore around x y",
        |world, args, _| order(world, args, Aim::Explore),
    )
    .original()
    .in_match(),
    verb(
        "heroes",
        "[kingdom]",
        "lists the heroes a kingdom, by name or id, holds, and what each is doing; without one, the kingdom played",
        |world, args, _| heroes(world, args),
    )
    .in_match(),
    verb(
        "save",
        "file",
        "saves the match as a saved game to the file named, as given, as the game menu's Save would",
        |world, args, _| save(world, args),
    )
    .in_match(),
    verb(
        "objectives",
        "[kingdom]",
        "lists the objectives a kingdom, by name or id, holds, in the order they show, each with where it stands; without one, the kingdom played",
        |world, args, _| objectives(world, args),
    )
    .in_match(),
    verb(
        "resources",
        "[kingdom]",
        "says how much money a kingdom, by name or id, has, and experience for special operations, then each resource's net a minute; without one, the kingdom played, and the same after what the button hovered buys",
        |world, args, _| resources(world, args),
    )
    .in_match(),
    verb(
        "settlements",
        "",
        "lists the settlements, with each one's side and the id of its centre",
        |world, args, _| no_args(args).map(|_| settlements(&world.resource::<Sim>().0)),
    )
    .in_match(),
    verb(
        "objects",
        "[kingdom | template ...]",
        "lists the buildings, organizations and flares on the map, each with its template, id, kingdom and place, and whether it's moving; given kingdoms, by name or id, or templates, only those, a word that names a kingdom taken as one",
        |world, args, _| Ok(objects(&world.resource::<Sim>().0, args)),
    )
    .dev()
    .in_match(),
    verb(
        "triggers",
        "[@id]",
        "lists the map's triggers, each with its id, its name, whether it's active or repeats and when it last ran; given an id, that one with its events, conditions and effects",
        |world, args, _| triggers(&world.resource::<Sim>().0, args),
    )
    .dev()
    .in_match(),
    verb(
        "stranded",
        "",
        "lists the units standing where they'd have no room if the match were saved and loaded: off the map or on ground they can't cross",
        |world, args, _| no_args(args).map(|_| stranded(&world.resource::<Sim>().0)),
    )
    .dev()
    .in_match(),
    verb(
        "ability",
        "thing ability target",
        "has a building or unit, by its id, or a lone unit's by its organization's, use an ability of its performer, by its definition's id, once on another thing, by its id, as a map's script can; refused silently where it couldn't fire on it now; only with the game's DevMode setting on, and in a multiplayer match only for a player whose name starts with %",
        |world, args, _| tell_ability(world, args),
    )
    .in_match(),
    verb(
        "select",
        "[@id ...]",
        "selects organizations, or one building or flare, of any side by their ids; without any, says what's selected",
        |world, args, _| select(world, args),
    )
    .in_match(),
    verb(
        "commission",
        "template [x y | hero]",
        "asks the selected building to commission a template it lists, or with x y, one that's flown or shipped in, to deliver it there, as the selected units that recruit, such as battleships, do; a settlement's company can be led by a hero from the pool",
        |world, args, _| commission(world, args),
    )
    .in_match()
    .completes(listed_templates),
    verb(
        "research",
        "technology",
        "asks the selected building to research a technology it lists",
        |world, args, _| research(world, args),
    )
    .in_match()
    .completes(listed_research),
    verb(
        "usefactionability",
        "n x y",
        "uses the nth of the faction's special operations, from 0 as the panel lists them, on the ground at x y",
        |world, args, _| use_faction_ability(world, args),
    )
    .original()
    .in_match(),
    verb(
        "pack",
        "",
        "packs up the selected building",
        |world, args, _| {
            building_order(world, args, |building| tgsim::Command::Pack { building })
        },
    )
    .in_match(),
    verb(
        "airattack",
        "(x y | @id)",
        "sends the selected airfield's or carrier's air attack at x y, or on a building or organization by its id",
        |world, args, _| air_attack(world, args),
    )
    .in_match(),
    verb(
        "airrecon",
        "x y",
        "sends the selected airfield's or carrier's air recon to x y",
        |world, args, _| air_recon(world, args),
    )
    .in_match(),
    verb(
        "escort",
        "on | off",
        "switches the selected airfield's or carrier's escort for its air attacks on or off",
        |world, args, _| escort(world, args),
    )
    .in_match(),
    verb(
        "sell",
        "",
        "sells the selected building",
        |world, args, _| {
            building_order(world, args, |building| tgsim::Command::Sell { building })
        },
    )
    .in_match(),
    verb(
        "disband",
        "organization",
        "disbands an organization, by its id",
        |world, args, _| disband(world, args),
    )
    .in_match(),
    verb(
        "attach",
        "organization",
        "attaches an organization, by its id, to an HQ with a place for it, or moves it on to the next",
        |world, args, _| attach(world, args, true),
    )
    .in_match(),
    verb(
        "detach",
        "organization",
        "detaches an organization, by its id, from its HQ",
        |world, args, _| attach(world, args, false),
    )
    .in_match(),
    verb(
        "attachhero",
        "organization hero",
        "puts a hero from its side's pool at the head of a company, by the company's id",
        |world, args, _| attach_hero(world, args),
    )
    .in_match(),
    verb(
        "detachhero",
        "organization",
        "sends the hero leading a company, by its id, back to its side's pool",
        |world, args, _| detach_hero(world, args),
    )
    .in_match(),
    verb(
        "unpack",
        "x y [degrees]",
        "sends the selected packed building to unpack at x y, facing that far counter-clockwise from the map's x axis",
        |world, args, _| unpack(world, args),
    )
    .in_match(),
    verb(
        "build",
        "organization template x y [degrees]",
        "sends an organization, by its id, to put up a building of template at x y, facing that far counter-clockwise from the map's x axis",
        |world, args, _| build(world, args),
    )
    .in_match(),
    verb(
        "repair",
        "organization building",
        "sends an organization, by its id, to repair a building, by its id",
        |world, args, _| repair(world, args),
    )
    .in_match(),
    verb(
        "cancelsite",
        "",
        "calls off the selected building site",
        |world, args, _| building_order(world, args, |building| {
            tgsim::Command::CancelConstruction { building }
        }),
    )
    .in_match(),
    verb(
        "trace",
        "[@id | off]",
        "logs a line each tick on a unit, by its id, or on each member of an organization, by its id: where it is, whether it's moving or why not, its route and what it's driving through; off stops; without, says what's traced",
        |world, args, _| trace(world, args),
    )
    .dev()
    .in_match(),
    verb(
        "stuck",
        "[@id]",
        "lists the units that have had a route for a while without leaving where they stand, each logged as a warning as it's found, with why; given a unit's or an organization's id, says how its move, or each member's, stands",
        |world, args, _| stuck(world, args),
    )
    .dev()
    .in_match(),
    verb(
        "destroyselected",
        "",
        "destroys the selected organizations",
        |world, args, _| destroy_selected(world, args),
    )
    .original()
    .dev()
    .in_match(),
    verb(
        "advance",
        "seconds",
        "plays that much of the game at once, paused or not, and says the game time it's reached",
        |world, args, _| advance(world, args),
    )
    .dev()
    .in_match(),
    verb(
        "look",
        "[hidden]",
        "says what the screen tells the person playing, in sections always in the same order: the time, the camera, resources, objectives, what's been said since the last look, what's selected, the buttons, then the player's things, others' in sight and the buildings the fog shows as last seen; hidden, for developing, adds what the fog hides",
        |world, args, _| look(world, args),
    )
    .in_match(),
    verb(
        "time",
        "",
        "says how far into the match it is, in seconds of game time",
        |world, _, _| Ok(format!("at {:.3}", world.resource::<Sim>().0.time)),
    )
    .in_match(),
    verb(
        "perf",
        "[clear]",
        "says how long the match's frames have taken and how many ticks each played, then how long ticks have taken and their slowest parts, in the game's copy of the match and any host's here, since the match began; clear starts again",
        |world, args, _| match args {
            [] => Ok(crate::perf::report(world)),
            ["clear"] => {
                crate::perf::clear(world);
                Ok(String::new())
            }
            _ => Err(usage("perf")),
        },
    )
    .dev()
    .in_match(),
    verb(
        "record",
        "[file]",
        "says how many steps the match has played, how many orders it's carried out and its hash, which copies of a match share while they've played out the same way; given a file, keeps the match so far there as a film, for tgserver to play again",
        |world, args, _| record(world, args),
    )
    .in_match(),
    verb(
        "fog",
        "",
        "lifts the fog of war from the screen, or lays it again",
        |world, args, _| no_args(args).map(|_| {
            let mut fog = world.resource_mut::<crate::fog::Fog>();
            fog.lifted = !fog.lifted;
            String::new()
        }),
    )
    .original()
    .dev()
    .in_match(),
    verb(
        "sun",
        "[preset]",
        "lights the map with a lighting preset's colours at once, by its id, e.g. sun_dusk, as a trigger setting the sun's colours would; without one, lists them",
        |world, args, _| sun(world, args),
    )
    .dev()
    .in_match(),
    verb(
        "gamespeed",
        "[speed]",
        "runs the game that many times as fast, 0.05 to 16; without, says how fast",
        |world, args, _| game_speed(world, args),
    )
    .original(),
    verb(
        "gamepause",
        "[1/0]",
        "pauses or resumes the game; without, switches",
        |world, args, _| game_pause(world, args),
    )
    .original(),
    verb(
        "set",
        "setting true|false",
        "changes a user setting the console can, e.g. ViewShowSubtitles",
        |world, args, _| set(world, args),
    )
    .original(),
    verb(
        "toggleuvar",
        "setting",
        "switches a user setting the console can, e.g. ViewShowSubtitles, from true to false or back",
        |world, args, _| toggle_uvar(world, args),
    )
    .original(),
    verb(
        "toggleshowzonesupply",
        "",
        "shows or hides the supply border",
        |world, args, _| no_args(args).map(|_| {
            let mut border = world.resource_mut::<crate::supply::Border>();
            border.0 = !border.0;
            String::new()
        }),
    )
    .original(),
    verb(
        "uiscale",
        "[scale]",
        "draws the interface that many times as big, 0.5 to 2, though smaller if the window's too narrow for it; without, says how big it's asked to be and is",
        |world, args, _| ui_scale(world, args),
    ),
    verb(
        "uitint",
        "[r g b [r g b]]",
        "shades the interface's backgrounds, borders and text from a dark colour toward a light one, each part 0 to 1; without, says them",
        |world, args, _| ui_tint(world, args),
    ),
    verb(
        "resolution",
        "[width height]",
        "resizes the window; without, says its size",
        |world, args, _| resolution(world, args),
    ),
    verb(
        "worldwar",
        "[status | territories [side] | armies [territory] | move army territory | buy army|tech id | upgrade army [division | all] | endturn | select [territory | army] | shop]",
        "plays World War II's map as its player: says how it stands, lists territories or armies, orders an army, buys, upgrades, ends the turn, selects on the map or opens the shop",
        |world, args, _| world_war(world, args),
    ),
];

pub(crate) fn find(name: &str) -> Option<&'static Verb> {
    let name = if name == "?" { "help" } else { name };
    VERBS.iter().find(|v| v.name.eq_ignore_ascii_case(name))
}

/// Runs a command, saying what it answers.
pub(crate) fn run_command(world: &mut World, words: &[String], depth: usize) {
    match execute(world, words, depth) {
        Ok(text) if text.is_empty() => {}
        Ok(text) => world.resource_mut::<Console>().say(&text),
        Err(e) => super::fail(world, &format!("{}: {e}", words[0].to_ascii_lowercase())),
    }
}

pub(super) type Reply = Result<String, String>;

fn execute(world: &mut World, words: &[String], depth: usize) -> Reply {
    let Some(verb) = find(&words[0]) else {
        return Err("no such command; help lists them".into());
    };
    if verb.dev {
        developing(world)?;
    }
    let playing =
        (world.get_resource::<State<Screen>>()).is_some_and(|s| *s.get() == Screen::Match);
    if verb.in_match && !playing {
        return Err("only during a match".into());
    }
    let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    (verb.run)(world, &args, depth)
}

pub(crate) fn usage(name: &str) -> String {
    let v = find(name).expect("a verb");
    format!("usage: {} {}", v.name, v.args)
}

pub(super) fn no_args(args: &[&str]) -> Result<(), String> {
    match args {
        [] => Ok(()),
        _ => Err("takes no words".into()),
    }
}

/// The id `word` names: `@` and its number, as the console writes one, so
/// an id is never taken for an amount or a place.
pub(crate) fn read_id(word: &str) -> Result<u32, String> {
    (word.strip_prefix('@').and_then(|n| n.parse().ok()))
        .ok_or_else(|| format!("{word:?} isn't an id, which is @ and a number"))
}

/// An id as the console writes it, which [`read_id`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ref(pub u32);

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "@{}", self.0)
    }
}

pub(crate) fn number(word: &str) -> Result<f32, String> {
    word.parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("{word:?} isn't a number"))
}

pub(crate) fn help(args: &[&str]) -> Reply {
    match args {
        [] => {
            let names: Vec<&str> = VERBS.iter().map(|v| v.name).collect();
            Ok(format!(
                "{}\nhelp <verb> says how to use one",
                names.join(" ")
            ))
        }
        [name] => {
            let v = find(name).ok_or("no such command")?;
            let dev = if v.dev { DEV_ONLY } else { "" };
            let original = if v.original { ORIGINAL } else { "" };
            Ok(format!(
                "{} {}\n  {}{dev}{original}",
                v.name, v.args, v.does
            ))
        }
        _ => Err(usage("help")),
    }
}

pub(crate) fn exec(world: &mut World, args: &[&str], depth: usize) -> Reply {
    let [path] = args else {
        return Err(usage("exec"));
    };
    if depth >= MAX_DEPTH {
        return Err(format!(
            "scripts run {MAX_DEPTH} deep; is {path} running itself?"
        ));
    }
    let script = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    // Ahead of whatever follows the exec.
    let mut console = world.resource_mut::<Console>();
    for words in script.lines().flat_map(commands).rev() {
        console.queued.push_front(Step::Command(words, depth + 1));
    }
    Ok(String::new())
}

/// What `help` adds to what a verb for developing the game does.
/// What `help` adds about a verb the original games also have.
const ORIGINAL: &str = "; the original games have it too, though not always taking the same words";

pub(crate) const DEV_ONLY: &str = "; only with --dev, in a match no other machine shares";

/// Why a verb for developing the game can't run, if it can't: only with
/// `--dev`, and never in a match another machine shares, so no real match
/// is changed or seen through by one.
pub(crate) fn developing(world: &World) -> Result<(), String> {
    if !world.get_resource::<crate::Dev>().is_some_and(|d| d.0) {
        return Err("only with --dev".into());
    }
    if (world.get_resource::<Orders>()).is_some_and(Orders::multiplayer) {
        return Err("only in a match no other machine shares".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_verbs_ignoring_case() {
        assert_eq!(find("LookAt").map(|v| v.name), Some("lookat"));
        assert_eq!(find("?").map(|v| v.name), Some("help"));
        assert!(find("wireframe").is_none());
    }
}
