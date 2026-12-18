//! The verbs the console knows, and carrying one out.

use bevy::prelude::*;

use crate::{Orders, Screen};

use super::camera::{camera, look_at, pitch, with_camera, yaw, zoom};
use super::interface::{game_pause, game_speed, screenshot, set, toggle_uvar, wait};
use super::parse::commands;
use super::play::{create, destroy_selected, placement_kingdom, player_kingdom, tell_ability};
use super::{Console, MAX_DEPTH, Step};

/// A verb, the words it takes and what it does.
pub(crate) struct Verb {
    pub(crate) name: &'static str,
    pub(crate) args: &'static str,
    pub(crate) does: &'static str,
    /// Carries it out, given its words and how deep in files it's run.
    run: fn(&mut World, &[&str], usize) -> Reply,
    /// It's for developing the game, so runs only where [`developing`] lets it.
    pub(crate) dev: bool,
    /// It runs only during a match.
    pub(crate) in_match: bool,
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
        dev: false,
        in_match: false,
    }
}

impl Verb {
    const fn dev(self) -> Verb {
        Verb { dev: true, ..self }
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
    ),
    verb(
        "echo",
        "text",
        "prints the text",
        |_, args, _| Ok(args.join(" ")),
    ),
    verb(
        "exec",
        "file",
        "runs the commands in a file, a line at a time",
        exec,
    ),
    verb(
        "quit",
        "",
        "ends the program",
        |world, _, _| {
            world.write_message(AppExit::Success);
            Ok(String::new())
        },
    ),
    verb(
        "screenshot",
        "file.png",
        "saves what the window shows to a file, answering once it's written",
        |world, args, _| screenshot(world, args),
    ),
    verb(
        "wait",
        "seconds",
        "lets that long go by before the next command",
        |world, args, _| wait(world, args),
    ),
    verb(
        "lookat",
        "[map x y | object thing]",
        "points the camera at a place on the map, in metres, or at a thing, by id or template; without one, says where it points, and whether the map's script is moving it",
        |world, args, _| look_at(world, args),
    )
    .in_match(),
    verb(
        "camera",
        "x y [height] [pitch]",
        "points the camera at x y from a height above the ground in metres, looking a pitch in degrees down",
        |world, args, _| camera(world, args),
    )
    .in_match(),
    verb(
        "zoom",
        "[0-1]",
        "zooms from 0, all the way out, to 1, all the way in; without a level, says it",
        |world, args, _| zoom(world, args),
    )
    .in_match(),
    verb(
        "yaw",
        "[degrees]",
        "turns the camera to look that far counter-clockwise from the map's x axis; without, back to the game's",
        |world, args, _| yaw(world, args),
    )
    .in_match(),
    verb(
        "pitch",
        "[degrees]",
        "tilts the camera that far down from level; without, back to the game's",
        |world, args, _| pitch(world, args),
    )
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
    .in_match(),
    verb(
        "create",
        "template [x y]",
        "raises an organization for the placement kingdom where the camera points, or at x y, and says its id",
        |world, args, _| create(world, args),
    )
    .dev()
    .in_match(),
    verb(
        "placementkingdom",
        "[kingdom]",
        "sets, by name or id, who owns what create raises; without one, lists the kingdoms",
        |world, args, _| placement_kingdom(world, args),
    )
    .dev()
    .in_match(),
    verb(
        "playerkingdom",
        "[kingdom]",
        "plays as a kingdom, by name or id; without one, lists them",
        |world, args, _| player_kingdom(world, args),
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
        "destroyselected",
        "",
        "destroys the selected organizations",
        |world, args, _| destroy_selected(world, args),
    )
    .dev()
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
    .dev()
    .in_match(),
    verb(
        "gamespeed",
        "[speed]",
        "runs the game that many times as fast, 0.05 to 16; without, says how fast",
        |world, args, _| game_speed(world, args),
    ),
    verb(
        "gamepause",
        "[1/0]",
        "pauses or resumes the game; without, switches",
        |world, args, _| game_pause(world, args),
    ),
    verb(
        "set",
        "setting true|false",
        "changes a user setting scripts can change, e.g. ViewShowSubtitles",
        |world, args, _| set(world, args),
    ),
    verb(
        "toggleuvar",
        "setting",
        "switches a user setting scripts can change, e.g. ViewShowSubtitles, from true to false or back",
        |world, args, _| toggle_uvar(world, args),
    ),
    verb(
        "toggleshowzonesupply",
        "",
        "shows or hides the supply border",
        |world, args, _| no_args(args).map(|_| {
            let mut border = world.resource_mut::<crate::supply::Border>();
            border.0 = !border.0;
            String::new()
        }),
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

/// The id `word` names, a number.
pub(crate) fn read_id(word: &str) -> Result<u32, String> {
    word.parse()
        .map_err(|_| format!("{word:?} isn't an id, which is a number"))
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
            Ok(format!("{} {}\n  {}{dev}", v.name, v.args, v.does))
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
