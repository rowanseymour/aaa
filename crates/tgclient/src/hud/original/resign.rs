//! The resign dialog as the original draws it, from its layout's
//! `GameMenuResignDialog` at its own rect: its panel and its three
//! buttons. What it offers, and what each button does, is the
//! [`Resigning`](crate::pause::Resigning) question both interfaces share.

use bevy::prelude::*;
use tgdata::widgets::{Rect, Widget};

use super::laid::{self, Kit};
use super::{Drawing, windows};
use crate::Loaded;
use crate::confirm::{Answer, Answers};
use crate::drawn::{self, Drawn, Picture};
use crate::pause::{RESIGN_BUTTONS, Resigning};
use crate::ui::Surface;

const WIDGET: &str = "GameMenuResignDialog";

/// A resign dialog that's up and not drawn yet.
type Undrawn = (With<Resigning>, Without<Drawn>);

/// The layout's buttons, top to bottom as the dialog offers them.
const SLOTS: [&str; 3] = ["ButtonResign", "ButtonLeaveGame", "ButtonCancel"];

/// The dialog's layout, read as the interface goes up.
#[derive(Resource)]
pub(super) struct Look(Widget);

pub(super) fn read(mut commands: Commands, loaded: Res<Loaded>) {
    let widgets = loaded.game.game_widgets();
    // Without the dialog in its layout, it's drawn as any question is.
    if let Some(widget) = widgets.iter().find(|w| w.name == WIDGET).cloned() {
        commands.insert_resource(Look(widget));
    }
}

/// Forgets the dialog's layout as the original's interface comes down.
pub(super) fn leave(mut commands: Commands) {
    commands.remove_resource::<Look>();
}

/// Draws each resign dialog that's up and not drawn yet in the original's
/// look, its buttons pressing its answers.
pub(super) fn draw(
    mut commands: Commands,
    look: Res<Look>,
    mut drawing: Drawing,
    dialogs: Query<(Entity, &Answers), Undrawn>,
    answers: Query<&Answer>,
) {
    if dialogs.is_empty() {
        return;
    }
    drawing.draw(|kit| {
        for (root, offered) in &dialogs {
            let offered: Vec<(Entity, &Answer)> = (offered.iter())
                .filter_map(|a| Some((a, answers.get(a).ok()?)))
                .collect();
            buttons(&mut commands, root, &look.0, &offered, kit);
            commands.entity(root).insert((Drawn, Surface::Clear));
        }
    });
}

/// Draws the dialog over `root`, each of its slots a button pressing the
/// answer it's for, saying the answer's words.
fn buttons(
    commands: &mut Commands,
    root: Entity,
    widget: &Widget,
    offered: &[(Entity, &Answer)],
    kit: &mut Kit,
) {
    let stage = windows::stage(commands, root);
    commands.entity(stage).insert(Picture);
    if let Some(view) = &widget.view {
        laid::elements(commands, stage, view, Rect::SCREEN, kit);
    }
    let at = widget.bounds(Rect::SCREEN);
    for (slot, id) in SLOTS.into_iter().zip(RESIGN_BUTTONS) {
        let (Some(slot), Some((pressed, answer))) =
            (widget.child(slot), offered.iter().find(|(_, a)| a.id == id))
        else {
            continue;
        };
        let said = Some(answer.words.as_str());
        let mut button = laid::saying(commands, stage, (slot, at), id, false, said, kit);
        button.observe(drawn::presses(*pressed));
    }
}
