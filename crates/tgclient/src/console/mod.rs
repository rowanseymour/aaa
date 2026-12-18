//! Runs script commands in the game's own style, from the files `--exec`
//! and `exec` name. The original games have no console to type them into,
//! and nor does this project: a person or a script drives the game through
//! the [driving port](remote) instead. A line holds
//! commands split by `;`, each a case-insensitive verb and its words, with
//! "quotes" around a word that has spaces; `#` or `//` makes the rest of a
//! line a comment. `help` lists the verbs.
//!
//! Commands run in turn, each once the one before has finished: a
//! screenshot is on disk, and the screen a click or a key leads to is up.
//! The [driving port](remote)'s requests take their turns among them.

mod camera;
mod driving;
mod interface;
mod look;
mod parse;
mod play;
mod remote;
mod verbs;
mod watch;

pub(crate) use interface::shot_taken;
pub(crate) use look::{Said, subtitle};
pub(crate) use verbs::run_command;

use std::collections::VecDeque;
use std::sync::mpsc::Sender;

use bevy::prelude::*;
use bevy::time::Real;

use crate::{Orders, Screen};
pub(crate) use remote::Remote;

/// Lines of what's been said kept, for tests to read.
const SCROLLBACK: usize = 200;
/// How deep scripts may run scripts, so one that runs itself stops.
const MAX_DEPTH: usize = 8;
/// Frames a click or a key is given to change the screen, and what it
/// changes to to be laid out, or a selection to be told to the match.
const SETTLE_FRAMES: u32 = 3;
/// Seconds a screenshot is waited for, a window that isn't being drawn
/// never giving one.
const SHOT_WAIT: f64 = 60.0;
/// Seconds a hurried scripted scene is waited for, one that never ends
/// holding up what follows for good otherwise.
const SCENE_WAIT: f64 = 300.0;

pub struct ConsolePlugin;

impl Plugin for ConsolePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Console>()
            .init_resource::<watch::Watch>()
            .init_resource::<Said>()
            .init_resource::<crate::drive::Over>()
            .add_systems(
                FixedUpdate,
                watch::look
                    .after(crate::ticking::Ticks)
                    .run_if(in_state(Screen::Match)),
            )
            .add_systems(OnExit(Screen::Match), |mut commands: Commands| {
                commands.insert_resource(watch::Watch::default());
                commands.insert_resource(Said::default());
            })
            .add_systems(PostUpdate, look::hear.run_if(in_state(Screen::Match)))
            .add_observer(shot_taken)
            .add_systems(
                PreUpdate,
                crate::drive::hold_over.after(bevy::picking::PickingSystems::Hover),
            )
            .add_systems(Startup, |mut console: ResMut<Console>| {
                // The first screen isn't laid out yet.
                console.settling = SETTLE_FRAMES;
            })
            .add_systems(Update, run);
    }
}

/// Whether the console has run everything it was given.
pub fn idle(console: Res<Console>) -> bool {
    console.queued.is_empty() && console.scripts.is_empty() && !console.waiting()
}

#[derive(Resource, Default)]
pub struct Console {
    /// What it has said, oldest first.
    lines: VecDeque<String>,
    /// What's left to run, in order.
    queued: VecDeque<Step>,
    /// How the driving port's request running went, for replying with
    /// once the screen has settled.
    driven: Option<Result<String, crate::drive::Refused>>,
    /// Screenshots asked for and not yet saved, which the next command
    /// waits for.
    shots: usize,
    /// When, on the clock that never pauses, the last was asked for.
    shot_asked: f64,
    /// Frames the next command waits for the screen to settle.
    settling: u32,
    /// Keys `press` holds down, to let go of.
    held: Vec<KeyCode>,
    /// The mouse button `mouse` holds down, to let go of.
    held_mouse: Option<MouseButton>,
    /// A click `mouse` gives once the screen has settled.
    click: Option<interface::Click>,
    /// When, on the clock that never pauses, `wait` is over.
    until: Option<f64>,
    /// When, on the clock that never pauses, `skipcutscene` began waiting
    /// for the scripted scene to end.
    scene_since: Option<f64>,
    /// A command that fails ends the game with an error, for a run that
    /// only plays out its scripts, whose results are wrong without them.
    pub(crate) strict: bool,
    /// Scripts held until a match starts, or the first menu is up.
    scripts: Vec<String>,
}

/// The cheats a game takes: script-commands#cheat-words.
#[derive(Resource, Default, Clone)]
pub struct Cheats {
    /// Each cheat's word in this game, with the long name of the verb it
    /// runs, e.g. `("enigma", "fog")`.
    pub words: &'static [(&'static str, &'static str)],
    /// Whether the game's settings allow them, its `AllowCheats`.
    pub allowed: bool,
}

/// What's logged when the game's `DevMode` setting is asked to change,
/// which stays off, `--dev` standing in for it:
/// script-commands#devmode-locked.
pub(crate) const DEV_MODE_OFF: &str = "DevMode = false";

impl Console {
    /// Runs a script once [`start_scripts`] says to.
    pub fn exec_on_start(&mut self, path: &str) {
        self.scripts.push(path.to_string());
    }

    /// Runs the cheat a line sent from the chat bar gives, if it gives one:
    /// script-commands#chat-runs-cheats.
    pub(crate) fn chatted(&mut self, line: &str) {
        let words: Vec<String> = line.split_whitespace().map(String::from).collect();
        if !words.is_empty() {
            self.queued.push_back(Step::Chatted(words));
        }
    }

    fn say(&mut self, text: &str) {
        for line in text.lines() {
            info!("console: {line}");
            self.lines.push_back(line.to_string());
            if self.lines.len() > SCROLLBACK {
                self.lines.pop_front();
            }
        }
    }
}

impl Console {
    /// Whether it has lines to run, or frames to let go by before the next,
    /// and isn't waiting on the clock, so nothing needs frames to take their
    /// time.
    pub(crate) fn busy(&self) -> bool {
        let clocked = self.until.is_some() || self.scene_since.is_some();
        !clocked && (self.settling > 0 || self.click.is_some() || !self.queued.is_empty())
    }

    /// Whether the command that last ran is still at work.
    fn waiting(&self) -> bool {
        self.shots > 0
            || self.settling > 0
            || self.click.is_some()
            || self.until.is_some()
            || self.scene_since.is_some()
    }
}

/// Something to run.
enum Step {
    /// A command's words, and how deep in scripts it is.
    Command(Vec<String>, usize),
    /// A request from the driving port, with where its reply goes.
    Drive(String, Sender<String>),
    /// Replies to a request, once what it did has settled.
    Reply(Sender<String>),
    /// A line sent from the chat bar, which runs only a cheat.
    Chatted(Vec<String>),
}

/// Queues the held scripts; added to where they start.
pub fn start_scripts(mut console: ResMut<Console>) {
    for path in std::mem::take(&mut console.scripts) {
        console
            .queued
            .push_back(Step::Command(vec!["exec".into(), path], 0));
    }
}

/// Runs what's been queued.
pub(crate) fn run(world: &mut World) {
    if let Some(remote) = world.get_resource::<Remote>() {
        let asked = remote.take();
        let mut console = world.resource_mut::<Console>();
        for (line, out) in asked {
            console.queued.push_back(Step::Drive(line, out));
        }
    }
    // A frame after they went down, so they were seen held together. A
    // click is answered as its button comes up, so the keys held with it
    // stay down a frame longer.
    if let Some(button) = world.resource_mut::<Console>().held_mouse.take() {
        crate::drive::mouse(world, button, bevy::input::ButtonState::Released);
    } else {
        let held = std::mem::take(&mut world.resource_mut::<Console>().held);
        crate::drive::release(world, &held);
    }
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let loading = world
        .get_resource::<State<Screen>>()
        .is_some_and(|s| *s.get() == Screen::Loading)
        // A match its host has yet to begin is as good as still loading.
        || world.get_resource::<Orders>().is_some_and(Orders::waiting)
        || awaiting_play(world);
    let cutscene = interface::cutscene(world);
    let mut console = world.resource_mut::<Console>();
    if console.until.is_some_and(|until| now >= until) {
        console.until = None;
    }
    let gave_up = console
        .scene_since
        .is_some_and(|since| now - since > SCENE_WAIT);
    if !cutscene || gave_up {
        console.scene_since = None;
    }
    if gave_up {
        fail(world, "skipcutscene: the scripted scene never ended");
        return;
    }
    if console.shots > 0 && now - console.shot_asked > SHOT_WAIT {
        console.shots = 0;
        console.say("screenshot: no frame came to save");
        if let Some(driven) = &mut console.driven {
            *driven = Err("no frame came to save".into());
        }
    }
    // Nor while a map loads, when what most commands are about isn't there,
    // nor until the match's interface is laid out: only those about what's
    // on the screen, such as the connection dialog over the loading screen.
    if loading {
        console.settling = 0;
        run_queued(world, true);
        world.resource_mut::<Console>().settling = SETTLE_FRAMES;
        return;
    }
    if console.settling > 0 {
        console.settling -= 1;
        return;
    }
    if let Some(click) = console.click.take() {
        if let Err(e) = click.press(world) {
            let mut console = world.resource_mut::<Console>();
            match console.driven.is_some() {
                true => console.driven = Some(Err(e)),
                false => fail(world, &format!("mouse: {e}")),
            }
        }
        return;
    }
    run_queued(world, false);
}

/// Runs what's queued until something's waited for, or while `loading`
/// only what [runs while loading](runs_while_loading).
fn run_queued(world: &mut World, loading: bool) {
    while !world.resource::<Console>().waiting() {
        let mut console = world.resource_mut::<Console>();
        if loading && !console.queued.front().is_some_and(runs_while_loading) {
            break;
        }
        let Some(step) = console.queued.pop_front() else {
            break;
        };
        match step {
            Step::Command(words, depth) => run_command(world, &words, depth),
            // Anything else is only chat.
            Step::Chatted(words) => {
                if verbs::cheat_word(world, &words[0]).is_some() {
                    run_command(world, &words, 0);
                }
            }
            Step::Drive(line, out) => {
                info!("drive: {line}");
                console.queued.push_front(Step::Reply(out));
                let driven = driving::run(world, &line);
                world.resource_mut::<Console>().driven = Some(driven);
            }
            Step::Reply(out) => {
                let replied = console.driven.take().unwrap_or(Ok("null".into()));
                let _ = out.send(driving::reply(replied));
            }
        }
    }
}

/// Says why a command failed, and ends a strict run with an error, before
/// anything after it runs.
pub(super) fn fail(world: &mut World, text: &str) {
    let mut console = world.resource_mut::<Console>();
    console.say(text);
    if console.strict {
        console.queued.clear();
        error!("{text}");
        world.write_message(AppExit::error());
    }
}

/// Whether `step` is only about what's on the screen, so runs while a
/// match loads.
fn runs_while_loading(step: &Step) -> bool {
    let on_screen = |words: &Vec<String>| words.first().is_some_and(|v| v == "screenshot");
    match step {
        Step::Command(words, _) => on_screen(words),
        Step::Drive(line, _) => driving::Request::parse(line).is_ok_and(|r| r.on_screen()),
        Step::Reply(_) => true,
        Step::Chatted(_) => false,
    }
}

/// Whether a loading screen is still up over a match that's yet to play
/// its first tick.
fn awaiting_play(world: &mut World) -> bool {
    let mut awaiting = world.query_filtered::<(), With<crate::loading::AwaitingPlay>>();
    awaiting.iter(world).next().is_some()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use bevy::input::ButtonState;
    use bevy::input::keyboard::KeyboardInput;
    use tgrender::shot::Taken;

    use super::parse::commands;
    use super::verbs::{DEV_ONLY, VERBS, developing};
    use super::*;

    #[test]
    fn busy_with_work_to_run_but_not_while_waiting_on_the_clock() {
        let mut console = Console::default();
        assert!(!console.busy());
        console.settling = 1;
        assert!(console.busy());
        console.settling = 0;
        console
            .queued
            .push_back(Step::Command(vec!["echo".into(), "a".into()], 0));
        assert!(console.busy());
        console.until = Some(1.0);
        assert!(!console.busy());
    }

    /// A world the console can run in, and what it has said since.
    fn console() -> World {
        let mut world = World::new();
        world.init_resource::<Console>();
        world.init_resource::<Time<Real>>();
        world.init_resource::<Messages<KeyboardInput>>();
        world.add_observer(shot_taken);
        world
    }

    fn enter(world: &mut World, line: &str) {
        let mut console = world.resource_mut::<Console>();
        for words in commands(line) {
            console.queued.push_back(Step::Command(words, 0));
        }
    }

    fn said(world: &World) -> Vec<&str> {
        let lines = world.resource::<Console>().lines.iter();
        lines.map(String::as_str).collect()
    }

    fn pass(world: &mut World, seconds: f64) {
        let mut time = world.resource_mut::<Time<Real>>();
        time.advance_by(Duration::from_secs_f64(seconds));
    }

    #[test]
    fn a_script_runs_before_what_follows_its_exec() {
        let script = std::env::temp_dir().join(format!("console-{}.txt", std::process::id()));
        std::fs::write(&script, "echo b; echo c\necho d\n").unwrap();
        let mut world = console();
        enter(
            &mut world,
            &format!("echo a; exec \"{}\"; echo e", script.display()),
        );
        run(&mut world);
        std::fs::remove_file(&script).unwrap();
        assert_eq!(said(&world), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn a_key_is_let_go_and_the_screen_settles_before_the_next_command() {
        let mut world = console();
        let (tx, _rx) = channel();
        let asked = Step::Drive(r#"{"request":"key","key":"esc"}"#.into(), tx);
        world.resource_mut::<Console>().queued.push_back(asked);
        enter(&mut world, "echo after");
        run(&mut world);
        assert!(said(&world).is_empty());
        for _ in 0..SETTLE_FRAMES {
            run(&mut world);
        }
        assert!(said(&world).is_empty(), "still settling");
        run(&mut world);
        assert_eq!(said(&world), ["after"]);
        let mut keys = world.resource_mut::<Messages<KeyboardInput>>();
        let keys = keys.drain();
        let states: Vec<ButtonState> = keys.map(|k| k.state).collect();
        assert_eq!(states, [ButtonState::Pressed, ButtonState::Released]);
    }

    #[test]
    fn only_what_is_about_the_screen_runs_while_a_match_loads() {
        let mut world = console();
        world.insert_resource(State::new(Screen::Loading));
        let (tx, rx) = channel();
        let asked = Step::Drive(r#"{"request":"press","button":"missing"}"#.into(), tx);
        world.resource_mut::<Console>().queued.push_back(asked);
        enter(&mut world, "echo after");
        run(&mut world);
        assert!(rx.try_recv().unwrap().contains(r#""error":"missing""#));
        assert!(said(&world).is_empty());
        world.insert_resource(State::new(Screen::Match));
        for _ in 0..=SETTLE_FRAMES {
            run(&mut world);
        }
        assert_eq!(said(&world), ["after"]);
    }

    #[test]
    fn wait_holds_the_next_command() {
        let mut world = console();
        enter(&mut world, "wait 2; echo after");
        run(&mut world);
        pass(&mut world, 1.0);
        run(&mut world);
        assert!(said(&world).is_empty());
        pass(&mut world, 1.5);
        run(&mut world);
        assert_eq!(said(&world), ["after"]);
    }

    #[test]
    fn a_request_is_replied_to_once_the_screen_has_settled() {
        let mut world = console();
        let (tx, rx) = channel();
        let asked = Step::Drive(r#"{"request":"key","key":"esc"}"#.into(), tx);
        world.resource_mut::<Console>().queued.push_back(asked);
        for _ in 0..=SETTLE_FRAMES {
            run(&mut world);
            assert!(rx.try_recv().is_err(), "still settling");
        }
        run(&mut world);
        assert_eq!(rx.try_recv().unwrap(), r#"{"ok":null}"#);
    }

    #[test]
    fn a_screenshot_holds_the_next_command_until_it_is_saved() {
        let mut world = console();
        enter(&mut world, "screenshot a.png; echo after");
        run(&mut world);
        run(&mut world);
        assert!(said(&world).is_empty(), "the file isn't written yet");
        world.trigger(Taken(Ok("a.png".into())));
        run(&mut world);
        assert_eq!(said(&world), ["saved a.png", "after"]);
    }

    #[test]
    fn a_screenshot_that_never_comes_is_given_up_on() {
        let mut world = console();
        enter(&mut world, "screenshot a.png; echo after");
        run(&mut world);
        pass(&mut world, SHOT_WAIT + 1.0);
        run(&mut world);
        assert_eq!(said(&world), ["screenshot: no frame came to save", "after"]);
    }

    #[test]
    fn a_strict_run_ends_with_an_error_at_a_failed_command() {
        let mut world = console();
        world.init_resource::<Messages<AppExit>>();
        world.resource_mut::<Console>().strict = true;
        enter(&mut world, "nosuchverb; echo after");
        run(&mut world);
        assert_eq!(said(&world), ["Unknown command: nosuchverb"]);
        let exits: Vec<AppExit> = world.resource_mut::<Messages<AppExit>>().drain().collect();
        assert_eq!(exits, [AppExit::error()]);
    }

    #[test]
    fn a_skipped_scene_holds_the_next_command_until_it_ends() {
        let mut world = console();
        world.resource_mut::<Console>().scene_since = Some(0.0);
        let mut sim = crate::orders::testing::fresh();
        sim.triggers.cutscene = true;
        world.insert_resource(crate::Sim(sim));
        enter(&mut world, "echo after");
        run(&mut world);
        assert!(said(&world).is_empty(), "the scene still plays");
        world.resource_mut::<crate::Sim>().0.triggers.cutscene = false;
        run(&mut world);
        assert_eq!(said(&world), ["after"]);
    }

    /// docs/script-commands.md is written from [`VERBS`], so the two can't drift;
    /// `UPDATE_DOCS=1` rewrites it.
    #[test]
    fn docs_list_the_verbs() {
        let mut page = String::from(
            "# Script commands\n\n\
             <!-- Written from the verbs in crates/tgclient/src/console/verbs.rs by the \
             docs_list_the_verbs test; run it with UPDATE_DOCS=1 to rewrite. -->\n\n\
             The original games' script commands this project runs, from the files \
             `--exec` and `exec` name. How lines are written is in \
             [the console module](../crates/tgclient/src/console/mod.rs). Words in \
             [brackets] are optional, and (a | b) means either. **Match** marks those \
             only during a match. One that can't run is unknown, as \
             [the original's](spec/script-commands.toml#refused-silently) are.\n",
        );
        let tick = |on: bool| if on { "✓" } else { "" };
        let dev = DEV_ONLY.trim_start_matches("; ");
        for (heading, dev_only) in [("Playing", false), ("Developer Only", true)] {
            page += &format!("\n## {heading}\n\n");
            if dev_only {
                page += &format!(
                    "These run {dev}. A cheat's long name, such as `fog`, also needs \
                     what [the cheats](spec/script-commands.toml#cheats-allowed) need, \
                     which the game's own word for it runs with no `--dev`.\n\n"
                );
            }
            page += "| Command | What it does | Match |\n|---|---|:-:|\n";
            for v in VERBS.iter().filter(|v| v.dev == dev_only) {
                let usage = format!("{} {}", v.name, v.args);
                page += &format!(
                    "| `{}` | {} | {} |\n",
                    usage.trim_end().replace('|', "\\|"),
                    v.does.replace('|', "\\|"),
                    tick(v.in_match),
                );
            }
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/script-commands.md");
        if std::env::var_os("UPDATE_DOCS").is_some() {
            std::fs::write(path, &page).unwrap();
        } else {
            // A Windows checkout may have given the page CRLF line endings.
            let on_disk = std::fs::read_to_string(path)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            assert!(
                on_disk == page,
                "docs/script-commands.md is stale; rerun this test with UPDATE_DOCS=1"
            );
        }
    }

    /// A match whose settings allow cheats, played here alone.
    fn cheatable() -> World {
        let mut world = console();
        world.insert_resource(State::new(Screen::Match));
        world.init_resource::<crate::fog::Fog>();
        world.insert_resource(Cheats {
            words: &[("enigma", "fog")],
            allowed: true,
        });
        world
    }

    fn lifted(world: &World) -> bool {
        world.resource::<crate::fog::Fog>().lifted
    }

    #[test]
    fn dev_verbs_are_unknown_without_dev() {
        let mut world = cheatable();
        enter(&mut world, "fog; playerkingdom; help fog");
        run(&mut world);
        assert_eq!(
            said(&world),
            [
                "Unknown command: fog",
                "Unknown command: playerkingdom",
                "help: Unknown command"
            ]
        );
        world.insert_resource(crate::Dev(true));
        assert_eq!(developing(&world), Ok(()));
        enter(&mut world, "fog");
        run(&mut world);
        assert!(lifted(&world));
        let (_host, joined, _) = crate::orders::testing::joined(&[1]);
        world.insert_resource(joined);
        assert_eq!(
            developing(&world),
            Err("only in a match no other machine shares".into())
        );
    }

    #[test]
    fn a_cheat_word_runs_only_in_a_single_player_match_that_allows_cheats() {
        let mut world = cheatable();
        enter(&mut world, "ENIGMA");
        run(&mut world);
        assert!(lifted(&world));
        assert!(verbs::help(&world, &[]).unwrap().contains("enigma"));
        world.resource_mut::<Cheats>().allowed = false;
        enter(&mut world, "enigma");
        run(&mut world);
        assert!(lifted(&world), "AllowCheats is off");
        assert_eq!(said(&world), ["Unknown command: enigma"]);
        world.resource_mut::<Cheats>().allowed = true;
        let (_host, joined, _) = crate::orders::testing::joined(&[1]);
        world.insert_resource(joined);
        assert!(
            verbs::available(&world, "enigma").is_none(),
            "a multiplayer match takes no cheats"
        );
        assert!(!verbs::help(&world, &[]).unwrap().contains("enigma"));
    }

    #[test]
    fn a_cheat_word_is_unknown_outside_a_match() {
        let mut world = cheatable();
        world.insert_resource(State::new(Screen::MainMenu));
        enter(&mut world, "enigma; lookat");
        run(&mut world);
        assert_eq!(
            said(&world),
            ["Unknown command: enigma", "Unknown command: lookat"]
        );
    }

    #[test]
    fn the_chat_bar_runs_cheats_and_nothing_else() {
        let mut world = cheatable();
        world.init_resource::<Messages<AppExit>>();
        world.resource_mut::<Console>().chatted("echo hi");
        world.resource_mut::<Console>().chatted("quit");
        world.resource_mut::<Console>().chatted("enigma");
        run(&mut world);
        assert!(lifted(&world));
        assert!(said(&world).is_empty());
        let exits = world.resource_mut::<Messages<AppExit>>().drain().count();
        assert_eq!(exits, 0);
    }

    #[test]
    fn the_dev_mode_setting_stays_off() {
        let mut world = console();
        enter(&mut world, "set DevMode true; toggleuvar devmode");
        run(&mut world);
        assert_eq!(said(&world), [DEV_MODE_OFF, DEV_MODE_OFF]);
    }
}
