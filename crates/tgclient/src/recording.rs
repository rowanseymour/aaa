//! Writing what the player presses in a match as a playthrough file, for
//! `tools/play.py` to play again: each press as the console line that makes
//! it, after the waits since the one before.
//!
//! Runs differ, so a press waits on what came about before it, which
//! another run may bring sooner or later: the last trigger to run, what the
//! player came to have, the map's script letting go of the view. Only the
//! rest of the time goes as a plain `wait`, as what the recorder can't
//! see, such as a fight, may have been what the player waited for.

use std::collections::HashSet;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use bevy::picking::events::PointerClick;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use crate::actions::{Aim, Page};
use crate::keys::{Bindings, Chord};
use crate::pointing::{Pointer, Pointing};
use crate::scripted_camera::Scripted;
use crate::ui::ButtonId;
use crate::{Focus, Loaded, Local, Sim};

/// The playthrough being written, and what it needs to write the next line.
#[derive(Resource)]
pub(crate) struct Recording {
    file: File,
    path: PathBuf,
    /// The map, for the file's first lines.
    map: String,
    /// The game time of the last line written, once the match has begun.
    last: Option<f32>,
    /// The ids of what was on the map as the match began, which every run
    /// gives the same; what's made in play may come by another id.
    placed: HashSet<u32>,
    since: Since,
}

/// What's come about since the last line, for the waits before the next.
#[derive(Default)]
struct Since {
    /// How many times each trigger had run by the last line.
    runs: Vec<u32>,
    /// The templates the player had at the last line.
    had: HashSet<String>,
    /// The templates the player has come to have since, and when.
    gained: Vec<(String, f32)>,
    /// Whether the map's script was moving the view when last looked.
    panning: bool,
    /// When the map's script last let go of the view.
    panned: Option<f32>,
}

impl Since {
    /// Starts afresh from how `sim` stands.
    fn reset(&mut self, sim: &tgsim::World, player: Option<u32>) {
        self.runs = sim.triggers.switches.iter().map(|s| s.runs).collect();
        self.had = owned(sim, player).map(str::to_string).collect();
        self.gained.clear();
        self.panned = None;
    }

    /// Notes what's come about that only shows while it's happening.
    fn watch(&mut self, sim: &tgsim::World, player: Option<u32>, panning: bool) {
        for template in owned(sim, player) {
            let known =
                self.had.contains(template) || self.gained.iter().any(|(t, _)| t == template);
            if !known {
                self.gained.push((template.to_string(), sim.time));
            }
        }
        if self.panning && !panning {
            self.panned = Some(sim.time);
        }
        self.panning = panning;
    }

    /// What to wait on, each with the game time it came about, in order.
    fn came_about(&self, sim: &tgsim::World, player: Option<u32>) -> Vec<(f32, String)> {
        let switches = sim.triggers.switches.iter().map(|s| (s.runs, s.last_ran));
        let ids = sim.triggers.list().iter().map(|t| t.id);
        let mut came: Vec<(f32, String)> = latest_trigger(&self.runs, ids.zip(switches))
            .into_iter()
            .collect();
        if let Some(kingdom) = player.map(|p| kingdom_word(sim, p)) {
            // What's gone again, such as a truck unpacked, would never be
            // found on another run.
            let has: HashSet<&str> = owned(sim, player).collect();
            let kept = (self.gained.iter()).filter(|(t, _)| has.contains(t.as_str()));
            came.extend(kept.map(|(t, at)| (*at, format!("exists {t} {kingdom}"))));
        }
        if let (Some(at), false) = (self.panned, self.panning) {
            came.push((at, "still camera".into()));
        }
        came.sort_by(|a, b| a.0.total_cmp(&b.0));
        came
    }
}

/// Of the triggers that have run since each had run `before` times, the
/// one that ran last, as a `wait` names it.
fn latest_trigger(
    before: &[u32],
    triggers: impl Iterator<Item = (u32, (u32, Option<f32>))>,
) -> Option<(f32, String)> {
    (triggers.enumerate())
        .filter_map(|(t, (id, (runs, at)))| {
            let ran = runs > before.get(t).copied().unwrap_or(0);
            ran.then_some((at?, id, runs))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(at, id, runs)| match runs {
            1 => (at, format!("trigger @{id}")),
            n => (at, format!("trigger @{id} times {n}")),
        })
}

/// The templates of what `player` has on the map.
fn owned(sim: &tgsim::World, player: Option<u32>) -> impl Iterator<Item = &str> {
    let buildings = (sim.buildings.iter())
        .filter(move |b| Some(b.owner) == player && !b.gone())
        .map(|b| b.template.as_str());
    let organizations = (0..sim.organizations.len())
        .filter(move |&r| Some(sim.organizations[r].owner) == player && !sim.destroyed(r))
        .map(|r| sim.organizations[r].template.as_str());
    buildings.chain(organizations)
}

/// How a line names `kingdom`: by name, unless that has a space in it.
fn kingdom_word(sim: &tgsim::World, kingdom: u32) -> String {
    let players = sim.sides.players.iter();
    match players.into_iter().find(|p| p.id == kingdom) {
        Some(p) if !p.name.contains(char::is_whitespace) => p.name.to_string(),
        _ => format!("@{kingdom}"),
    }
}

/// The lines that wait from `last` to `now`, given what `came` about
/// between, each with when: a wait on each, then a plain one for the time
/// after the last of them.
fn waits(last: f32, now: f32, came: &[(f32, String)]) -> Vec<String> {
    let mut lines: Vec<String> = (came.iter())
        .map(|(at, what)| match limit(at - last) {
            Some(within) => format!("wait {what} within {within}"),
            None => format!("wait {what}"),
        })
        .collect();
    let from = came.last().map_or(last, |(at, _)| *at);
    if now - from >= 0.05 {
        lines.push(format!("wait {:.1}", now - from));
    }
    lines
}

/// The game seconds a wait on something allows for what took `took` this
/// run: twice that, for a slower run, in tens; none where `tools/play.py`'s
/// own limit allows that.
fn limit(took: f32) -> Option<u32> {
    // tools/play.py's DEFAULT_LIMIT.
    const DEFAULT: u32 = 30;
    let limit = ((took * 2.0 / 10.0).ceil() as u32).max(1) * 10;
    (limit > DEFAULT).then_some(limit)
}

impl Recording {
    /// Starts the file at `path`, for a match of `map` played by `program`.
    pub(crate) fn create(path: PathBuf, map: &str) -> std::io::Result<Self> {
        Ok(Recording {
            file: File::create(&path)?,
            path,
            map: map.to_string(),
            last: None,
            placed: HashSet::new(),
            since: Since::default(),
        })
    }

    /// Writes `lines`, after the waits for what's come about since the
    /// last, and starts watching afresh.
    fn note(&mut self, sim: &tgsim::World, player: Option<u32>, lines: &[String]) {
        let came = self.since.came_about(sim, player);
        self.write(sim.time, &came, lines);
        self.since.reset(sim, player);
    }

    /// Writes `lines`, after the waits for what `came` about since the last.
    fn write(&mut self, now: f32, came: &[(f32, String)], lines: &[String]) {
        let mut out = String::new();
        match self.last {
            // Too short to say, so it counts towards the next wait.
            Some(last) if came.is_empty() && now - last < 0.05 => {}
            Some(last) => {
                for line in waits(last, now, came) {
                    out += &line;
                    out.push('\n');
                }
                self.last = Some(now);
            }
            None => self.last = Some(now),
        }
        for line in lines {
            out += line;
            out.push('\n');
        }
        // Written as it's played, so a match that ends badly keeps it.
        if let Err(e) = self.file.write_all(out.as_bytes()) {
            warn!("recording to {}: {e}", self.path.display());
        }
    }
}

/// Whether the file's been headed yet.
pub(crate) fn begun(recording: Res<Recording>) -> bool {
    recording.last.is_some()
}

/// Heads the file with the map, and notes what's on
/// the map to begin with.
pub(crate) fn begin(mut recording: ResMut<Recording>, sim: Res<Sim>, local: Res<Local>) {
    let sim = &sim.0;
    recording.placed = (sim.buildings.iter().map(|b| b.id))
        .chain(sim.organizations.iter().map(|r| r.id))
        .collect();
    let head = [
        "# Recorded from a match played. Where a plain wait stood for".into(),
        "# something coming about, waiting on it plays again more surely.".into(),
        format!("map {}", recording.map),
    ];
    recording.note(sim, local.0, &head);
}

/// Notes what comes about between the lines that only shows as it does.
pub(crate) fn watch(
    mut recording: ResMut<Recording>,
    sim: Res<Sim>,
    local: Res<Local>,
    scripted: Query<&Scripted>,
) {
    let panning = (scripted.iter()).any(|s| s.panning(&sim.0.triggers, local.0));
    recording.since.watch(&sim.0, local.0, panning);
}

/// A click on the map: on what the cursor's over, or else the ground there.
/// One on the minimap that gives an order is written as given on the
/// ground there; one there that only moves the view isn't.
pub(crate) fn map_clicks(
    mut recording: ResMut<Recording>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    pointer: Pointer,
    focus: Res<Focus>,
    page: Res<Page>,
    (loaded, sim, local): (Res<Loaded>, Res<Sim>, Res<Local>),
) {
    let pressed = [MouseButton::Left, MouseButton::Right].map(|b| buttons.just_pressed(b));
    let button = match pressed {
        [true, _] => "left",
        [_, true] => "right",
        _ => return,
    };
    let Some(at) = pointer.at(&loaded.map.ground) else {
        return;
    };
    let on_minimap = matches!(at, Pointing::Minimap(_));
    if on_minimap && button == "left" {
        return;
    }
    let [x, y] = at.point();
    let sim = &sim.0;
    let target = match focus.piece() {
        Some(piece) if !on_minimap && !aimed_at_ground(*page) => {
            called(sim, local.0, &recording.placed, piece)
        }
        _ => Called::Place(x, y),
    };
    let held = Chord::held_with(KeyCode::KeyA, &keys);
    let held = [
        (held.shift, "shift-"),
        (held.ctrl, "ctrl-"),
        (held.alt, "alt-"),
    ];
    let chord: String = held.iter().filter(|(on, _)| *on).map(|(_, w)| *w).collect();
    let note = match &target {
        Called::MadeInPlay(_, template) => {
            format!("  # {template}, made in play: another run may give it another id")
        }
        _ => String::new(),
    };
    let target = target.word();
    let lines = [format!("mouse {chord}{button} {target}{note}")];
    recording.note(sim, local.0, &lines);
}

/// A key that gives something, as the hotkey file writes it.
pub(crate) fn keys_pressed(
    mut recording: ResMut<Recording>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Bindings>,
    sim: Res<Sim>,
    local: Res<Local>,
) {
    let lines: Vec<String> = (keys.get_just_pressed())
        .map(|&key| Chord::held_with(key, &keys))
        .filter(|chord| chord.key == KeyCode::Escape || bindings.binds(chord))
        .filter_map(|chord| chord.written())
        .map(|chord| format!("press {chord}"))
        .collect();
    if !lines.is_empty() {
        recording.note(&sim.0, local.0, &lines);
    }
}

/// A button pressed, by its id.
pub(crate) fn button_pressed(
    activate: On<Activate>,
    ids: Query<&ButtonId>,
    mouse: Res<ButtonInput<MouseButton>>,
    recording: Option<ResMut<Recording>>,
    sim: Option<Res<Sim>>,
    local: Option<Res<Local>>,
) {
    // A button activates for a right click too, which
    // [`button_right_clicked`] writes.
    if mouse.just_released(MouseButton::Right) {
        return;
    }
    let (Some(mut recording), Some(sim), Ok(id)) = (recording, sim, ids.get(activate.entity))
    else {
        return;
    };
    if recording.last.is_none() {
        return;
    }
    let player = local.and_then(|l| l.0);
    recording.note(&sim.0, player, &[format!("click {}", id.0)]);
}

/// A button clicked with the right mouse button, by its id.
pub(crate) fn button_right_clicked(
    click: On<PointerClick>,
    ids: Query<&ButtonId>,
    recording: Option<ResMut<Recording>>,
    sim: Option<Res<Sim>>,
    local: Option<Res<Local>>,
) {
    if click.button != PointerButton::Secondary {
        return;
    }
    let (Some(mut recording), Some(sim), Ok(id)) = (recording, sim, ids.get(click.entity)) else {
        return;
    };
    if recording.last.is_none() {
        return;
    }
    let player = local.and_then(|l| l.0);
    recording.note(&sim.0, player, &[format!("click {} right", id.0)]);
}

/// Whether a click on the map now gives a place rather than a thing, as
/// putting something down there does.
fn aimed_at_ground(page: Page) -> bool {
    matches!(
        page,
        Page::Placing(_)
            | Page::Delivering(_)
            | Page::Rally
            | Page::AirRecon
            | Page::Flaring(..)
            | Page::Aiming(Aim::Unpack)
    )
}

/// How a line names a thing clicked on the map.
#[derive(Debug, PartialEq)]
enum Called {
    /// By its id, the same every run: it was on the map to begin with.
    Placed(u32),
    /// By its template, which names the player's first of it, as it is.
    Template(String),
    /// By where it stands: a building made in play, which stays put.
    Place(f32, f32),
    /// By its id and template: made in play, and not the first of it.
    MadeInPlay(u32, String),
}

impl Called {
    fn word(&self) -> String {
        match self {
            Called::Placed(id) | Called::MadeInPlay(id, _) => format!("@{id}"),
            Called::Template(template) => template.clone(),
            Called::Place(x, y) => format!("{x:.0} {y:.0}"),
        }
    }
}

/// How to name `piece` so `mouse` finds it on another run.
fn called(
    sim: &tgsim::World,
    player: Option<u32>,
    placed: &HashSet<u32>,
    piece: tgsim::Piece,
) -> Called {
    let (id, template) = match piece {
        tgsim::Piece::Building(b) => (sim.buildings[b].id, &sim.buildings[b].template),
        tgsim::Piece::Organization(r) => (sim.organizations[r].id, &sim.organizations[r].template),
    };
    if placed.contains(&id) {
        return Called::Placed(id);
    }
    if crate::console::first_named(sim, player, template.as_str()) == Some(piece) {
        return Called::Template(template.to_string());
    }
    match piece {
        tgsim::Piece::Building(b) => {
            let [x, y] = sim.buildings[b].position;
            Called::Place(x, y)
        }
        tgsim::Piece::Organization(_) => Called::MadeInPlay(id, template.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_called_by_what_finds_it_again() {
        let sim = crate::orders::testing::fresh();
        let (first, second) = (tgsim::Piece::Organization(0), tgsim::Piece::Organization(1));
        let placed = HashSet::from([1, 3]);
        assert_eq!(called(&sim, Some(1), &placed, second), Called::Placed(3));
        assert_eq!(Called::Placed(3).word(), "@3");
        let none = HashSet::new();
        assert_eq!(
            called(&sim, Some(1), &none, first),
            Called::Template("squad".into())
        );
        assert_eq!(
            called(&sim, Some(1), &none, second),
            Called::MadeInPlay(3, "squad".into())
        );
        assert_eq!(
            called(&sim, Some(2), &none, second),
            Called::Template("squad".into())
        );
    }

    #[test]
    fn a_press_waits_on_what_came_about_then_the_rest_of_the_time() {
        let came = [(12.0, "trigger 32".into()), (40.0, "still camera".into())];
        assert_eq!(
            waits(10.0, 43.5, &came),
            ["wait trigger 32", "wait still camera within 60", "wait 3.5"]
        );
        assert_eq!(
            waits(10.0, 40.02, &came),
            ["wait trigger 32", "wait still camera within 60"]
        );
        assert_eq!(waits(10.0, 12.5, &[]), ["wait 2.5"]);
        assert_eq!(limit(0.0), None);
        assert_eq!(limit(15.0), None);
        assert_eq!(limit(26.0), Some(60));
    }

    #[test]
    fn the_trigger_waited_on_is_the_last_to_run() {
        let triggers = [
            (29, (1, Some(3.0))),
            (30, (4, Some(8.0))),
            (31, (2, Some(9.0))),
        ];
        assert_eq!(
            latest_trigger(&[0, 3, 0], triggers.into_iter()),
            Some((9.0, "trigger @31 times 2".into()))
        );
        assert_eq!(
            latest_trigger(&[1, 3, 2], triggers.into_iter()),
            Some((8.0, "trigger @30 times 4".into()))
        );
        assert_eq!(latest_trigger(&[1, 4, 2], triggers.into_iter()), None);
    }

    #[test]
    fn what_the_player_comes_to_have_is_waited_on() {
        let mut sim = crate::orders::testing::fresh();
        let mut since = Since::default();
        since.reset(&sim, Some(1));
        sim.organizations[0].template = "truck".into();
        sim.time = 4.0;
        since.watch(&sim, Some(1), false);
        sim.time = 6.0;
        since.watch(&sim, Some(1), false);
        assert_eq!(
            since.came_about(&sim, Some(1)),
            [(4.0, "exists truck kingdom_1".into())]
        );
        sim.organizations[0].template = "depot".into();
        assert_eq!(since.came_about(&sim, Some(1)), []);
        since.reset(&sim, Some(1));
        assert_eq!(since.came_about(&sim, Some(1)), []);
    }

    #[test]
    fn the_view_let_go_is_waited_on() {
        let mut sim = crate::orders::testing::fresh();
        let mut since = Since::default();
        since.reset(&sim, Some(1));
        since.watch(&sim, Some(1), true);
        assert_eq!(since.came_about(&sim, Some(1)), []);
        sim.time = 3.0;
        since.watch(&sim, Some(1), false);
        assert_eq!(
            since.came_about(&sim, Some(1)),
            [(3.0, "still camera".into())]
        );
    }

    #[test]
    fn lines_wait_for_the_game_time_between_them() {
        let dir = std::env::temp_dir().join(format!("recording-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        let mut recording = Recording::create(path.clone(), "tutorial01").unwrap();
        recording.write(5.0, &[], &["map tutorial01".into()]);
        recording.write(5.02, &[], &["click action.1".into()]);
        recording.write(9.5, &[], &["press esc".into()]);
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            written,
            "map tutorial01\nclick action.1\nwait 4.5\npress esc\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
