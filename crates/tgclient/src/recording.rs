//! Writing what the player presses in a match as a playthrough file, for
//! `tools/play.py` to play again: each press as the console line that makes
//! it, after a `wait` for the game time since the one before.
//!
//! Runs differ, so the waits are where a recorded file needs going over:
//! one that waits on what the player was waiting for, such as money, plays
//! again more surely than one waiting as long as the player did.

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
        })
    }

    /// Writes `lines`, after a wait for the game time since the last.
    fn write(&mut self, now: f32, lines: &[String]) {
        let mut out = String::new();
        match self.last {
            // Too short to say, so it counts towards the next wait.
            Some(last) if now - last < 0.05 => {}
            Some(last) => {
                out += &format!("wait {:.1}\n", now - last);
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
pub(crate) fn begin(mut recording: ResMut<Recording>, sim: Res<Sim>) {
    let sim = &sim.0;
    recording.placed = (sim.buildings.iter().map(|b| b.id))
        .chain(sim.organizations.iter().map(|r| r.id))
        .collect();
    let head = [
        "# Recorded from a match played. A wait for what the player waited".into(),
        "# for, such as `until 120 exists <template>`, plays again more surely.".into(),
        format!("map {}", recording.map),
    ];
    recording.write(sim.time, &head);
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
    let lines = [
        format!("lookat {target}"),
        format!("pointer {target}{note}"),
        format!("mouse {chord}{button}"),
    ];
    recording.write(sim.time, &lines);
}

/// A key that gives something, as the hotkey file writes it.
pub(crate) fn keys_pressed(
    mut recording: ResMut<Recording>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Bindings>,
    sim: Res<Sim>,
) {
    let lines: Vec<String> = (keys.get_just_pressed())
        .map(|&key| Chord::held_with(key, &keys))
        .filter(|chord| chord.key == KeyCode::Escape || bindings.binds(chord))
        .filter_map(|chord| chord.written())
        .map(|chord| format!("press {chord}"))
        .collect();
    if !lines.is_empty() {
        recording.write(sim.0.time, &lines);
    }
}

/// A button pressed, by its id.
pub(crate) fn button_pressed(
    activate: On<Activate>,
    ids: Query<&ButtonId>,
    mouse: Res<ButtonInput<MouseButton>>,
    recording: Option<ResMut<Recording>>,
    sim: Option<Res<Sim>>,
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
    recording.write(sim.0.time, &[format!("click {}", id.0)]);
}

/// A button clicked with the right mouse button, by its id.
pub(crate) fn button_right_clicked(
    click: On<PointerClick>,
    ids: Query<&ButtonId>,
    recording: Option<ResMut<Recording>>,
    sim: Option<Res<Sim>>,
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
    recording.write(sim.0.time, &[format!("click {} right", id.0)]);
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
            Called::Placed(id) | Called::MadeInPlay(id, _) => id.to_string(),
            Called::Template(template) => template.clone(),
            Called::Place(x, y) => format!("{x:.0} {y:.0}"),
        }
    }
}

/// How to name `piece` so `lookat` and `pointer` find it on another run.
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
    fn lines_wait_for_the_game_time_between_them() {
        let dir = std::env::temp_dir().join(format!("recording-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        let mut recording = Recording::create(path.clone(), "tutorial01").unwrap();
        recording.write(5.0, &["map tutorial01".into()]);
        recording.write(5.02, &["click action.1".into()]);
        recording.write(9.5, &["press esc".into()]);
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            written,
            "map tutorial01\nclick action.1\nwait 4.5\npress esc\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
