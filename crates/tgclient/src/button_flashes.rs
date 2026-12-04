//! Interface buttons flashing for triggers' `flash_ui_button`, found by the
//! command each sends, for either interface to draw: a grid slot by the
//! commands it last carried, any other button by its own.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::actions::{SLOTS, Shown};
use crate::{Loaded, Sim};

/// The command a button other than the grid's sends, as the game names
/// it, which a trigger flashes it by. It keeps the last it was given
/// while hidden.
#[derive(Component, Default)]
pub(crate) struct Sends(pub(crate) String);

/// The buttons flashing, each with when it began on the real clock.
#[derive(Resource)]
pub(crate) struct ButtonFlashes {
    look: tgdata::TargetFlash,
    /// The commands each grid slot last carried, which an empty slot
    /// keeps, in lower case.
    carried: [Vec<String>; SLOTS],
    /// Which slots had a button when last looked at.
    showing: [bool; SLOTS],
    grid: [Option<f32>; SLOTS],
    /// Other buttons' flashes, by the command they send, in lower case.
    others: Vec<(String, f32)>,
    /// How many of the sim's scripted shows have been looked at.
    seen: usize,
}

impl ButtonFlashes {
    fn new(look: tgdata::TargetFlash) -> Self {
        ButtonFlashes {
            look,
            carried: Default::default(),
            showing: [false; SLOTS],
            grid: [None; SLOTS],
            others: Vec::new(),
            seen: 0,
        }
    }

    /// Whether a flash that began at `began` shows its border at `now`.
    fn on(&self, began: f32, now: f32) -> bool {
        let half = (now - began) / self.look.toggle;
        (0.0..self.look.toggles as f32).contains(&half) && (half as u64).is_multiple_of(2)
    }

    /// Whether the grid's button in `slot` shows its border at `now`.
    pub(crate) fn slot(&self, slot: usize, now: f32) -> bool {
        self.grid[slot].is_some_and(|began| self.on(began, now))
    }

    /// Whether the button sending `command` shows its border at `now`.
    pub(crate) fn sends(&self, command: &str, now: f32) -> bool {
        (self.others.iter())
            .any(|(c, began)| c.eq_ignore_ascii_case(command) && self.on(*began, now))
    }

    /// Takes in the grid's buttons as they are now: replacing them clears
    /// the flashes of those that were showing.
    fn regrid(&mut self, shown: &Shown) {
        let showing = shown.entries.map(|e| e.is_some());
        if showing == self.showing && self.carried_now(shown) {
            return;
        }
        for slot in 0..SLOTS {
            if self.showing[slot] {
                self.grid[slot] = None;
            }
            if showing[slot] {
                self.carried[slot] = shown.carries[slot]
                    .iter()
                    .map(|c| c.to_lowercase())
                    .collect();
            }
        }
        self.showing = showing;
    }

    /// Whether the showing slots carry what they did.
    fn carried_now(&self, shown: &Shown) -> bool {
        (0..SLOTS).filter(|&s| self.showing[s]).all(|s| {
            let now = &shown.carries[s];
            now.len() == self.carried[s].len()
                && now
                    .iter()
                    .zip(&self.carried[s])
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }

    /// Flashes the button sending `command` from `now`, again if it
    /// already was: the grid slot carrying it, one showing before one
    /// that's empty, or else whatever other button sends it.
    fn start(&mut self, command: &str, now: f32) {
        let command = command.to_lowercase();
        let carrying = |s: &usize| self.carried[*s].contains(&command);
        let showing = (0..SLOTS).filter(|&s| self.showing[s]).find(carrying);
        match showing.or_else(|| (0..SLOTS).find(carrying)) {
            Some(slot) => self.grid[slot] = Some(now),
            None => {
                self.others.retain(|(c, _)| *c != command);
                self.others.push((command, now));
            }
        }
    }

    /// Lets go of the flashes that have run out.
    fn end(&mut self, now: f32) {
        let length = self.look.toggle * self.look.toggles as f32;
        let running = |began: f32| now - began < length;
        for flash in &mut self.grid {
            *flash = flash.filter(|&b| running(b));
        }
        self.others.retain(|&(_, b)| running(b));
    }
}

/// The flashes as they show now, for whatever draws a button.
#[derive(SystemParam)]
pub(crate) struct Flashing<'w> {
    flashes: Option<Res<'w, ButtonFlashes>>,
    time: Option<Res<'w, Time<Real>>>,
}

impl Flashing<'_> {
    fn now(&self) -> f32 {
        self.time.as_ref().map_or(0.0, |t| t.elapsed_secs())
    }

    /// Whether the grid's button in `slot` shows its border.
    pub(crate) fn slot(&self, slot: usize) -> bool {
        (self.flashes.as_ref()).is_some_and(|f| f.slot(slot, self.now()))
    }

    /// Whether the button sending `command` shows its border.
    pub(crate) fn sends(&self, command: &str) -> bool {
        (self.flashes.as_ref()).is_some_and(|f| f.sends(command, self.now()))
    }
}

pub(crate) fn setup(mut commands: Commands, loaded: Res<Loaded>) {
    commands.insert_resource(ButtonFlashes::new(loaded.game.button_flash()));
}

/// Starts the flashes triggers ask for, and ends those run out or cleared.
pub(crate) fn follow(
    sim: Res<Sim>,
    shown: Res<Shown>,
    time: Res<Time<Real>>,
    mut flashes: ResMut<ButtonFlashes>,
) {
    let now = time.elapsed_secs();
    flashes.regrid(&shown);
    let scripted = &sim.0.triggers.shown;
    for s in scripted.get(flashes.seen..).unwrap_or_default() {
        if let tgsim::Scripted::FlashButton(command) = &s.scripted {
            flashes.start(command, now);
        }
    }
    flashes.seen = scripted.len();
    flashes.end(now);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::Entry;

    fn flashes() -> ButtonFlashes {
        ButtonFlashes::new(tgdata::TargetFlash {
            toggle: 0.5,
            toggles: 16,
        })
    }

    /// A grid with `carries` in slot 0 and nothing else.
    fn grid(carries: Option<&str>) -> Shown {
        let mut shown = Shown::default();
        if let Some(command) = carries {
            shown.entries[0] = Some(Entry::Pack);
            shown.carries[0] = vec![command.to_string()];
        }
        shown
    }

    #[test]
    fn a_button_flashes_for_eight_seconds_on_the_real_clock() {
        let mut f = flashes();
        f.start("MessageLogToggle", 1.0);
        let beat: Vec<bool> = (0..4)
            .map(|i| f.sends("messagelogtoggle", 1.1 + 0.5 * i as f32))
            .collect();
        assert_eq!(beat, [true, false, true, false]);
        assert!(f.sends("MessageLogToggle", 8.1), "the last blink");
        assert!(!f.sends("MessageLogToggle", 9.1), "over");
        f.end(9.1);
        assert!(f.others.is_empty());
    }

    #[test]
    fn a_grid_flash_finds_its_slot_by_command_and_ends_when_the_grid_changes() {
        let mut f = flashes();
        f.regrid(&grid(Some("ActorCommand move")));
        // Compared whole.
        f.start("ActorCommand mov", 0.0);
        assert!(!f.slot(0, 0.1));
        f.start("actorcommand MOVE", 0.0);
        assert!(f.slot(0, 0.1));
        f.regrid(&grid(Some("ActorCommand move")));
        assert!(f.slot(0, 0.1), "unchanged");
        f.regrid(&grid(Some("ActorCommand pack")));
        assert!(!f.slot(0, 0.1), "cleared as it's replaced");
    }

    #[test]
    fn an_empty_slot_keeps_its_command_and_its_flash() {
        let mut f = flashes();
        f.regrid(&grid(Some("ActorCommand recruit")));
        f.regrid(&grid(None));
        f.start("ActorCommand recruit", 0.0);
        assert!(f.slot(0, 0.1));
        f.regrid(&grid(None));
        assert!(f.slot(0, 1.1), "still running while empty");
        f.regrid(&grid(Some("ActorCommand recruit")));
        assert!(f.slot(0, 1.1), "shown again part-way through");
    }

    #[test]
    fn a_showing_slot_carrying_the_command_is_flashed_before_an_empty_one() {
        let mut f = flashes();
        f.regrid(&grid(Some("ActorCommand pack")));
        let mut later = Shown::default();
        later.entries[3] = Some(Entry::Pack);
        later.carries[3] = vec!["ActorCommand pack".to_string()];
        f.regrid(&later);
        f.start("ActorCommand pack", 0.0);
        assert!(f.slot(3, 0.1) && !f.slot(0, 0.1));
    }
}
