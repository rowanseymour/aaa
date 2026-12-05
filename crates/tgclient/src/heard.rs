//! Telling the map's triggers what the player does in the interface: the
//! commands they listen for, and what's selected while any tests that.
//! Both go as orders, so every copy of the match hears them on one tick.

use bevy::prelude::*;
use tgsim::{Command, Piece};

use crate::intent::Intent;
use crate::{Local, Orders, PerMatch, Screen, Selected, SelectedBuilding, Sim};

pub struct HeardPlugin;

impl Plugin for HeardPlugin {
    fn build(&self, app: &mut App) {
        app.init_per_match::<Said>().add_systems(
            Update,
            (
                // Hearing a press on the grid it was pressed on, as it's
                // carried out.
                tell_heard
                    .after(crate::keys::send)
                    .before(crate::actions::act),
                tell_selected,
            )
                .run_if(in_state(Screen::Match)),
        );
    }
}

/// The selection last told to the match, which plays it only later.
#[derive(Resource, Default)]
struct Said(Option<Vec<Piece>>);

/// Tells the triggers of each command asked for that they listen for.
fn tell_heard(
    mut intents: MessageReader<Intent>,
    sim: Res<Sim>,
    local: Res<Local>,
    shown: Option<Res<crate::actions::Shown>>,
    orders: Option<ResMut<Orders>>,
) {
    let asked: Vec<&Intent> = intents.read().collect();
    let (Some(player), Some(mut orders)) = (local.0, orders) else {
        return;
    };
    for Intent(asked) in asked {
        let command = shown
            .as_deref()
            .and_then(|shown| in_grid(asked, shown))
            .unwrap_or_else(|| runs(asked));
        hear(&sim.0, &mut orders, player, command);
    }
}

/// Tells the triggers `player` ran `command`, if they listen for it.
pub(crate) fn hear(sim: &tgsim::World, orders: &mut Orders, player: u32, command: &str) {
    if sim.triggers.listening.contains(&command.to_lowercase()) {
        let heard = Command::Heard {
            command: command.to_string(),
        };
        _ = orders.give(sim, player, heard);
    }
}

/// The command what's asked for runs: a widget, where the interface asks
/// by its name, runs the original's command for it.
pub(crate) fn runs(asked: &str) -> &str {
    RUNS.iter()
        .find(|(widget, _)| asked.eq_ignore_ascii_case(widget))
        .map_or(asked, |&(_, command)| command)
}

/// The command a grid button runs, where `asked` presses one by its
/// widget's name: whatever its slot holds now.
fn in_grid<'a>(asked: &str, shown: &'a crate::actions::Shown) -> Option<&'a str> {
    let slot = (0..crate::actions::SLOTS)
        .find(|&s| asked.eq_ignore_ascii_case(&crate::actions::widget(s)))?;
    shown.carries[slot].first().map(String::as_str)
}

/// The widgets the interface asks for by name, with the command each runs.
const RUNS: &[(&str, &str)] = &[
    ("ButtonMessageLog", "MessageLogToggle"),
    (crate::control_groups::TOGGLE_STRIP, "ShowFloater 1"),
    (crate::special_ops::TOGGLE_COLUMN, "ShowFloater 2"),
];

/// Tells the triggers what's selected whenever it changes, while any
/// trigger tests it.
fn tell_selected(
    selected: Res<Selected>,
    building: Res<SelectedBuilding>,
    sim: Res<Sim>,
    local: Res<Local>,
    orders: Option<ResMut<Orders>>,
    mut said: ResMut<Said>,
) {
    let (Some(player), Some(mut orders)) = (local.0, orders) else {
        return;
    };
    if !sim.0.triggers.watches_selection {
        return;
    }
    let pieces = pieces(&selected.0, building.0);
    if said.0.as_ref() == Some(&pieces) {
        return;
    }
    if orders
        .give(
            &sim.0,
            player,
            Command::Select {
                pieces: pieces.clone(),
            },
        )
        .is_ok()
    {
        said.0 = Some(pieces);
    }
}

/// The selection as the triggers take it.
fn pieces(organizations: &[usize], building: Option<usize>) -> Vec<Piece> {
    let organizations = organizations.iter().map(|&r| Piece::Organization(r));
    organizations.chain(building.map(Piece::Building)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_widget_runs_its_command_and_a_command_itself() {
        assert_eq!(runs("ButtonMessageLog"), "MessageLogToggle");
        assert_eq!(runs("ActorCommand move"), "ActorCommand move");
    }

    #[test]
    fn a_grid_button_runs_what_its_slot_holds_now() {
        let mut shown = crate::actions::Shown::default();
        shown.carries[10] = vec!["ActorCommand hq_attach".to_string()];
        let pressed = crate::actions::widget(10);
        assert_eq!(in_grid(&pressed, &shown), Some("ActorCommand hq_attach"));
        // An empty slot runs nothing, and a command is no widget.
        assert_eq!(in_grid(&crate::actions::widget(11), &shown), None);
        assert_eq!(in_grid("ActorCommand move", &shown), None);
    }

    #[test]
    fn a_selection_is_its_organizations_or_its_building() {
        assert_eq!(
            pieces(&[2, 0], None),
            [Piece::Organization(2), Piece::Organization(0)]
        );
        assert_eq!(pieces(&[], Some(3)), [Piece::Building(3)]);
    }
}
