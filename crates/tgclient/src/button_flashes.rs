//! Interface buttons flashing for triggers' `flash_ui_button`, found by the
//! command each sends, for either interface to draw: a grid slot by the
//! commands it last carried, any other button by its own.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::actions::{SLOTS, Shown};
use crate::{Loaded, Selected, Sim};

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
    /// Formation buttons' flashes, by the command they send, in lower
    /// case, and whether it was the group display's rather than the
    /// regiment display's: only the display up as the flash began has it.
    formations: Vec<(String, bool, f32)>,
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
            formations: Vec::new(),
            seen: 0,
        }
    }

    /// Flashes for a test: the button sending `command`, from the start.
    #[cfg(test)]
    pub(crate) fn sending(command: &str) -> Self {
        let mut flashes = ButtonFlashes::new(tgdata::TargetFlash {
            toggle: 0.5,
            toggles: 16,
        });
        flashes.start(command, None, 0.0);
        flashes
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

    /// Whether the button sending `command` shows its border at `now`, a
    /// formation button's in the group display if `several`, else the
    /// regiment display.
    pub(crate) fn sends(&self, command: &str, several: bool, now: f32) -> bool {
        if (command.get(..FORMATION.len())).is_some_and(|c| c.eq_ignore_ascii_case(FORMATION)) {
            return self.formation(command, several, now);
        }
        (self.others.iter())
            .any(|(c, began)| c.eq_ignore_ascii_case(command) && self.on(*began, now))
    }

    /// Whether the formation button sending `command` in the group
    /// display, if `several`, or else the regiment display, shows its
    /// border at `now`.
    fn formation(&self, command: &str, several: bool, now: f32) -> bool {
        (self.formations.iter()).any(|(c, group, began)| {
            *group == several && c.eq_ignore_ascii_case(command) && self.on(*began, now)
        })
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
    /// that's empty, a formation button of the display up now, `several`
    /// for the group display's (none for neither), or else whatever other
    /// button sends it.
    fn start(&mut self, command: &str, display: Option<bool>, now: f32) {
        let command = command.to_lowercase();
        if command.starts_with(FORMATION) {
            if let Some(several) = display {
                (self.formations).retain(|(c, group, _)| *c != command || *group != several);
                self.formations.push((command, several, now));
            }
            return;
        }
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
        self.formations.retain(|&(_, _, b)| running(b));
    }
}

/// How a formation button's command starts, in lower case.
const FORMATION: &str = "formationchange ";

/// The flashes as they show now, for whatever draws a button.
#[derive(SystemParam)]
pub(crate) struct Flashing<'w> {
    flashes: Option<Res<'w, ButtonFlashes>>,
    time: Option<Res<'w, Time<Real>>>,
    formations: Option<Res<'w, crate::formations::Formations>>,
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
        let several = (self.formations.as_ref()).is_some_and(|f| f.several);
        (self.flashes.as_ref()).is_some_and(|f| f.sends(command, several, self.now()))
    }
}

pub(crate) fn setup(mut commands: Commands, loaded: Res<Loaded>) {
    commands.insert_resource(ButtonFlashes::new(loaded.game.button_flash()));
}

/// Starts the flashes triggers ask for, and ends those run out or cleared.
pub(crate) fn follow(
    sim: Res<Sim>,
    shown: Res<Shown>,
    selected: Res<Selected>,
    time: Res<Time<Real>>,
    mut flashes: ResMut<ButtonFlashes>,
) {
    let now = time.elapsed_secs();
    flashes.regrid(&shown);
    // The regiment display's up for one, the group display's for several.
    let display = (!selected.0.is_empty()).then_some(selected.0.len() > 1);
    let scripted = &sim.0.triggers.shown;
    for s in scripted.get(flashes.seen..).unwrap_or_default() {
        if let tgsim::Scripted::FlashButton(command) = &s.scripted {
            flashes.start(command, display, now);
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
        f.start("MessageLogToggle", None, 1.0);
        let beat: Vec<bool> = (0..4)
            .map(|i| f.sends("messagelogtoggle", false, 1.1 + 0.5 * i as f32))
            .collect();
        assert_eq!(beat, [true, false, true, false]);
        assert!(f.sends("MessageLogToggle", false, 8.1), "the last blink");
        assert!(!f.sends("MessageLogToggle", false, 9.1), "over");
        f.end(9.1);
        assert!(f.others.is_empty());
    }

    #[test]
    fn a_grid_flash_finds_its_slot_by_command_and_ends_when_the_grid_changes() {
        let mut f = flashes();
        f.regrid(&grid(Some("ActorCommand move")));
        // Compared whole.
        f.start("ActorCommand mov", None, 0.0);
        assert!(!f.slot(0, 0.1));
        f.start("actorcommand MOVE", None, 0.0);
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
        f.start("ActorCommand recruit", None, 0.0);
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
        f.start("ActorCommand pack", None, 0.0);
        assert!(f.slot(3, 0.1) && !f.slot(0, 0.1));
    }

    #[test]
    fn a_formation_flash_reaches_only_the_display_up_as_it_began() {
        let mut f = flashes();
        let command = "FormationChange 2 %i";
        f.start(command, None, 0.0);
        assert!(!f.sends(command, false, 0.1) && !f.sends(command, true, 0.1));
        f.start(command, Some(false), 0.0);
        assert!(f.sends("formationchange 2 %I", false, 0.1));
        assert!(!f.sends(command, true, 0.1), "not the group display's");
        assert!(!f.sends("FormationChange 1 %i", false, 0.1));
        f.end(8.0);
        assert!(f.formations.is_empty());
    }

    #[test]
    fn a_formation_button_flashes_as_either_interface_asks_by_its_command() {
        #[derive(Resource, Default)]
        struct Seen(bool);
        let mut flashes = flashes();
        flashes.start("FormationChange 1 %i", Some(true), 0.0);
        let mut app = App::new();
        let mut formations = crate::formations::Formations::default();
        formations.several = true;
        app.insert_resource(flashes)
            .insert_resource(formations)
            .init_resource::<Time<Real>>()
            .init_resource::<Seen>()
            .add_systems(Update, |f: Flashing, mut seen: ResMut<Seen>| {
                seen.0 = f.sends("FormationChange 1 %i");
            });
        app.update();
        assert!(app.world().resource::<Seen>().0);
    }
}
