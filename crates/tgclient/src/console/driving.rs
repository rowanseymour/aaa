//! What the driving port is asked, and what it answers: only what a person
//! playing has, so a script can't skip the interface or see through the
//! fog by mistake. A request is a JSON object naming it, such as
//! `{"request": "press", "button": "action.recruit"}`, and is answered with
//! `{"ok": ...}`, or with a refusal, whose `error` is its kind, such as
//! `{"error": "dimmed", "button": ..., "why": ...}`.
//!
//! [`Request`] lists the requests, each named in snake case. What they
//! answer with is what the console's verbs of the same name print as text,
//! such as [`look::Look`], and a refusal is a [`Refused`]. What the screen
//! says comes between replies, as [`look::Heard`] events, such as
//! `{"event": "message", "at": 10.3, "kind": ..., "about": 13399, "text": ...}`.
//!
//! Requests run in turn with the console's lines, each answered once the
//! screen has settled after it, as a line is.

use bevy::prelude::*;
use serde::Deserialize;

use crate::drive::Refused;
use crate::{Orders, Screen};

use super::interface::{self, Click, Lands};
use super::{Console, SETTLE_FRAMES, look, play, watch};

/// A request, by what it's named in its `request`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Request {
    /// Presses a button on screen, by its id, as `ui` lists them, refusing
    /// one that's dimmed.
    Press {
        button: String,
        #[serde(default)]
        mouse: Mouse,
    },
    /// Holds the pointer over a button, or takes it off without one.
    Hover {
        #[serde(default)]
        button: Option<String>,
    },
    /// Clicks the map, on a thing the player knows of or the ground at a
    /// place, with keys held.
    Click {
        #[serde(default)]
        mouse: Mouse,
        #[serde(default)]
        held: Vec<Held>,
        on: Target,
    },
    /// Presses a key as a hotkey file writes it, such as `esc`.
    Key { key: String },
    /// What the screen shows.
    Look {},
    /// The buttons on screen.
    Ui {},
    /// Pauses the match, or plays it on.
    Pause { paused: bool },
    /// Plays the match on at once, for game seconds.
    Advance { seconds: f32 },
    /// Whether the match is over, and how it's come out.
    Outcome {},
    /// The units stuck where they stand.
    Stuck {},
    /// Saves the match to a file, as the game menu's Save would.
    Save { file: String },
    /// Saves what the screen shows to a PNG file, replying once it's written.
    Screenshot { file: String },
    /// Ends the program, as the game menu's Quit would.
    Quit {},
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mouse {
    #[default]
    Left,
    Right,
}

impl From<Mouse> for MouseButton {
    fn from(mouse: Mouse) -> MouseButton {
        match mouse {
            Mouse::Left => MouseButton::Left,
            Mouse::Right => MouseButton::Right,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Held {
    Shift,
    Ctrl,
    Alt,
}

/// Where a click lands: `{"object": id}` or `{"map": [x, y]}`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Target {
    Object(u32),
    Map([f32; 2]),
}

impl Request {
    pub(super) fn parse(line: &str) -> Result<Request, Refused> {
        serde_json::from_str(line).map_err(|e| Refused::BadRequest { why: e.to_string() })
    }

    /// Whether it's only about what's on the screen, so runs while a match
    /// loads.
    pub(super) fn on_screen(&self) -> bool {
        matches!(
            self,
            Request::Press { .. }
                | Request::Hover { .. }
                | Request::Ui {}
                | Request::Screenshot { .. }
        )
    }

    /// Whether it's about a match, so is refused outside one.
    fn in_match(&self) -> bool {
        !self.on_screen() && !matches!(self, Request::Key { .. } | Request::Quit {})
    }
}

/// Carries out a request, answering with what it found, if anything.
pub(super) fn run(world: &mut World, line: &str) -> Result<String, Refused> {
    let request = Request::parse(line)?;
    if (world.get_resource::<Orders>()).is_some_and(Orders::multiplayer) {
        return Err(Refused::Shared);
    }
    let playing =
        (world.get_resource::<State<Screen>>()).is_some_and(|s| *s.get() == Screen::Match);
    if request.in_match() && !playing {
        return Err(Refused::NotInMatch);
    }
    let settle = |world: &mut World| world.resource_mut::<Console>().settling = SETTLE_FRAMES;
    match request {
        Request::Press { button, mouse } => {
            let ui = interface::ui(world);
            let shown = ui
                .buttons
                .iter()
                .find(|b| b.id.eq_ignore_ascii_case(&button));
            let shown = shown.ok_or(Refused::Missing { button })?;
            if let Some(why) = &shown.dimmed {
                return Err(Refused::Dimmed {
                    button: shown.id.clone(),
                    why: why.clone(),
                });
            }
            interface::click_ui(world, &shown.id.clone(), mouse.into(), &[])?;
        }
        Request::Hover { button } => {
            crate::drive::hover(world, button.as_deref())?;
            settle(world);
        }
        Request::Click { mouse, held, on } => {
            let lands = match on {
                Target::Object(id) if look::knows(world, id) => Lands::On(id.to_string()),
                Target::Object(id) => return Err(Refused::Unknown { thing: id }),
                Target::Map(at) => Lands::Clear(at),
            };
            let keys = held.iter().map(|held| match held {
                Held::Shift => KeyCode::ShiftLeft,
                Held::Ctrl => KeyCode::ControlLeft,
                Held::Alt => KeyCode::AltLeft,
            });
            let click = Click {
                button: mouse.into(),
                keys: keys.collect(),
                lands,
            };
            interface::aim(world, click)?;
        }
        Request::Key { key } => interface::key(world, &key)?,
        Request::Look {} => return Ok(data(&look::Look::of(world, false, false)?)),
        Request::Ui {} => return Ok(data(&interface::ui(world))),
        Request::Pause { paused } => {
            interface::game_pause(world, &[if paused { "1" } else { "0" }])?;
        }
        Request::Advance { seconds } => {
            let time = play::play_for(world, seconds)?;
            return Ok(format!(r#"{{"time":{}}}"#, data(&time)));
        }
        Request::Outcome {} => {
            let sim = &world.resource::<crate::Sim>().0;
            return Ok(data(&play::Outcome::of(sim)));
        }
        Request::Stuck {} => return Ok(data(&watch::stuck_units(world))),
        Request::Save { file } => _ = play::save(world, &[&file])?,
        Request::Screenshot { file } => _ = interface::screenshot(world, &[&file])?,
        Request::Quit {} => _ = world.write_message(AppExit::Success),
    }
    Ok("null".into())
}

/// What a reply holds, as JSON, its fields in the order they're declared.
fn data(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("replies serialize")
}

/// A request's reply, as the line sent back.
pub(super) fn reply(replied: Result<String, Refused>) -> String {
    match replied {
        Ok(value) => format!(r#"{{"ok":{value}}}"#),
        Err(refused) => data(&refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_read_by_name() {
        assert_eq!(
            Request::parse(r#"{"request":"click","mouse":"right","on":{"map":[10,20.5]}}"#),
            Ok(Request::Click {
                mouse: Mouse::Right,
                held: Vec::new(),
                on: Target::Map([10.0, 20.5]),
            })
        );
        assert_eq!(
            Request::parse(r#"{"request":"click","held":["shift"],"on":{"object":13392}}"#),
            Ok(Request::Click {
                mouse: Mouse::Left,
                held: vec![Held::Shift],
                on: Target::Object(13392),
            })
        );
        assert_eq!(
            Request::parse(r#"{"request":"look"}"#),
            Ok(Request::Look {})
        );
        for wrong in [
            r#"{"request":"move","things":[1]}"#,
            r#"{"request":"press"}"#,
            r#"{"request":"look","hidden":true}"#,
            "look",
        ] {
            let refused = Request::parse(wrong);
            assert!(
                matches!(refused, Err(Refused::BadRequest { .. })),
                "{wrong}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_refusal_is_its_kind_and_reason() {
        let dimmed = Refused::Dimmed {
            button: "action.pack".into(),
            why: "Cannot pack".into(),
        };
        assert_eq!(
            reply(Err(dimmed)),
            r#"{"error":"dimmed","button":"action.pack","why":"Cannot pack"}"#
        );
        let blocked = Refused::NotClear {
            at: [10.0, 20.0],
            by: Some(13392),
            under: "building usa_corps 13392 is".into(),
        };
        assert_eq!(
            reply(Err(blocked)),
            r#"{"error":"not_clear","at":[10.0,20.0],"by":13392}"#
        );
        assert_eq!(reply(Ok("null".into())), r#"{"ok":null}"#);
    }

    #[test]
    fn a_match_another_machine_shares_is_refused() {
        let mut world = World::new();
        let (_host, joined, _) = crate::orders::testing::joined(&[1]);
        world.insert_resource(joined);
        assert_eq!(run(&mut world, r#"{"request":"ui"}"#), Err(Refused::Shared));
    }

    #[test]
    fn only_what_is_on_screen_is_asked_outside_a_match() {
        let mut world = World::new();
        world.insert_resource(State::new(Screen::MainMenu));
        assert_eq!(
            run(&mut world, r#"{"request":"outcome"}"#),
            Err(Refused::NotInMatch)
        );
    }
}
