//! The game menu as the original draws it, from its layout's
//! `GameMenuDialog`: its tiled panel and a button in each of its slots.
//! What's offered, and what each entry does, is the menu both interfaces
//! share ([`pause`](crate::pause)); this says which slot each fills.

use bevy::prelude::*;
use tgdata::widgets::{Rect, Widget};

use super::laid::{self, Kit};
use super::{Drawing, windows};
use crate::Loaded;
use crate::drawn::{self, Drawn, Picture};
use crate::pause::{Entries, Entry, Role, Undrawn};
use crate::ui::{ButtonId, Surface};

const WIDGET: &str = "GameMenuDialog";

/// Each of the layout's slots, and what fills it: the first of those
/// roles the menu offers.
const SLOTS: [(&str, &[Role]); 7] = [
    ("ButtonOptions", &[Role::Options]),
    ("ButtonLoad", &[Role::Load]),
    ("ButtonSave", &[Role::Save]),
    ("ButtonConnectionStatus", &[Role::Connection]),
    // Leaving, or else resigning, takes the leave entry's slot.
    (LEAVE, &[Role::Leave, Role::Resign]),
    ("ButtonQuit", &[Role::Quit]),
    ("ButtonReturnToGame", &[Role::Return]),
];

/// The slot whose words are the entry's own, as they're worked out as the
/// menu opens, rather than the layout's.
const LEAVE: &str = "ButtonFinished";

/// The menu's layout, read as the interface goes up.
#[derive(Resource)]
pub(super) struct Look(Widget);

pub(super) fn read(mut commands: Commands, loaded: Res<Loaded>) {
    let widgets = loaded.game.game_widgets();
    // Without the menu in its layout, it keeps our look.
    if let Some(widget) = widgets.iter().find(|w| w.name == WIDGET).cloned() {
        commands.insert_resource(Look(widget));
    }
}

/// Which of `entries` fills `slot`.
fn filling<'a>(slot: &str, entries: &[(Entity, &'a Entry)]) -> Option<(Entity, &'a Entry)> {
    let (_, roles) = SLOTS.iter().find(|(s, _)| s.eq_ignore_ascii_case(slot))?;
    roles
        .iter()
        .find_map(|&role| entries.iter().find(|(_, e)| e.role == role).copied())
}

/// Draws each menu that's up and not drawn yet in the original's look,
/// its buttons pressing its entries.
pub(super) fn draw(
    mut commands: Commands,
    look: Res<Look>,
    mut drawing: Drawing,
    menus: Query<(Entity, &Entries), Undrawn>,
    entries: Query<&Entry>,
) {
    if menus.is_empty() {
        return;
    }
    drawing.draw(|kit| {
        for (overlay, offered) in &menus {
            let offered = offered.listed(&entries);
            slots(&mut commands, overlay, &look.0, &offered, kit);
            commands.entity(overlay).insert((Drawn, Surface::Clear));
        }
    });
}

/// Draws the menu over `overlay`, a button in each slot pressing the entry
/// that fills it, greyed where none does or it's greyed.
fn slots(
    commands: &mut Commands,
    overlay: Entity,
    widget: &Widget,
    offered: &[(Entity, &Entry)],
    kit: &mut Kit,
) {
    let stage = windows::stage(commands, overlay);
    commands.entity(stage).insert(Picture);
    if let Some(view) = &widget.view {
        laid::elements(commands, stage, view, Rect::SCREEN, kit);
    }
    let at = widget.bounds(Rect::SCREEN);
    for slot in (widget.children.iter()).filter(|c| c.name.as_str().starts_with("Button")) {
        let entry = filling(slot.name.as_str(), offered).filter(|(_, e)| !e.greyed);
        let id = entry.map_or("", |(_, e)| e.role.id());
        let said = (slot.name == LEAVE)
            .then(|| filling(LEAVE, offered).map(|(_, e)| e.words.as_str()))
            .flatten();
        let mut button = laid::saying(commands, stage, (slot, at), id, entry.is_none(), said, kit);
        match entry {
            Some((pressed, _)) => _ = button.observe(drawn::presses(pressed)),
            // Greyed, as ours are, it's nothing the console can press.
            None => _ = button.remove::<ButtonId>(),
        }
    }
}

/// Forgets the menu's layout as the original's interface comes down.
pub(super) fn leave(mut commands: Commands) {
    commands.remove_resource::<Look>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(role: Role, words: &str, greyed: bool) -> Entry {
        Entry {
            role,
            words: words.into(),
            greyed,
        }
    }

    #[test]
    fn leaving_fills_its_slot_or_else_resigning_does() {
        let resign = entry(Role::Resign, "Resign", false);
        let leave = entry(Role::Leave, "Abort Mission", false);
        let (a, b) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
        );
        let both = [(a, &resign), (b, &leave)];
        assert_eq!(filling(LEAVE, &both).map(|f| f.0), Some(b));
        assert_eq!(filling(LEAVE, &both[..1]).map(|f| f.0), Some(a));
        assert!(filling("ButtonOptions", &both).is_none());
        assert!(filling("ButtonSeparator", &both).is_none());
    }
}
