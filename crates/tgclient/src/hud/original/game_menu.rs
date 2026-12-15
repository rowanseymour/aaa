//! The game menu as the original draws it, from its layout's
//! `GameMenuDialog`: its tiled panel and a button in each of its slots.
//! What's offered, and what each entry does, is the menu both interfaces
//! share ([`pause`](crate::pause)), whose entries name the slots they fill.

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::text::Font as Face;
use bevy::ui_widgets::Activate;
use tgdata::widgets::{Rect, Widget};

use super::DRAWN;
use super::laid::{self, Kit, Stage};
use super::lettering::Letters;
use crate::pause::{Entries, Entry, LEAVE, Overlay, RESIGN};
use crate::ui::{ButtonId, Surface};
use crate::{Loaded, Local, Sim};

const WIDGET: &str = "GameMenuDialog";

/// The menu's layout, read as the interface goes up.
#[derive(Resource)]
pub(super) struct Look(Widget);

/// A menu drawn in the original's look.
#[derive(Component)]
pub(super) struct Restyled;

/// What an entry hidden under the drawn menu was [`called`](crate::ui::called),
/// for the drawn button to be called in its place.
#[derive(Component)]
pub(super) struct Moved(String);

pub(super) fn read(mut commands: Commands, loaded: Res<Loaded>) {
    let widgets = loaded.game.game_widgets();
    // Without the menu in its layout, it keeps our look.
    if let Some(widget) = widgets.iter().find(|w| w.name == WIDGET).cloned() {
        commands.insert_resource(Look(widget));
    }
}

/// Which entry fills `slot`: leaving takes the slot the layout has for it,
/// or else resigning does.
fn filling<'a>(
    slot: &str,
    entries: &'a [(Entity, &Entry, Option<&ButtonId>)],
) -> Option<&'a (Entity, &'a Entry, Option<&'a ButtonId>)> {
    let named = |name: &str| {
        entries
            .iter()
            .find(|(_, e, _)| e.slot.eq_ignore_ascii_case(name))
    };
    match slot.eq_ignore_ascii_case(LEAVE) {
        true => named(LEAVE).or_else(|| named(RESIGN)),
        false => named(slot),
    }
}

/// A menu still in our look.
type Unstyled = (With<Overlay>, Without<Restyled>);

/// Draws the menu in the original's look in place of ours when it goes
/// up, its buttons pressing ours.
#[allow(clippy::too_many_arguments)]
pub(super) fn restyle(
    mut commands: Commands,
    look: Res<Look>,
    loaded: Res<Loaded>,
    sim: Res<Sim>,
    local: Res<Local>,
    mut images: ResMut<Assets<Image>>,
    mut faces: ResMut<Assets<Face>>,
    formats: Res<CompressedImageFormatSupport>,
    mut letters: ResMut<Letters>,
    overlays: Query<(Entity, &Children), Unstyled>,
    columns: Query<&Children, With<Entries>>,
    entries: Query<(Entity, &Entry, Option<&ButtonId>)>,
) {
    if overlays.is_empty() {
        return;
    }
    let game = &loaded.game;
    let skin = super::skin(game, &sim, &local);
    let strings = game.strings();
    let mut pictures = super::Pictures::new(game, skin.as_ref(), &mut images, formats.0);
    let mut kit = Kit {
        pictures: &mut pictures,
        letters: &mut letters,
        faces: &mut faces,
        strings: &strings,
    };
    for (overlay, children) in &overlays {
        let Some(column) = children.iter().find(|&c| columns.contains(c)) else {
            continue;
        };
        let offered: Vec<_> = (columns.get(column).into_iter().flatten())
            .filter_map(|&c| entries.get(c).ok())
            .collect();
        draw(&mut commands, overlay, &look.0, &offered, &mut kit);
        commands
            .entity(column)
            .entry::<Node>()
            .and_modify(|mut n| n.display = Display::None);
        for (entry, _, id) in &offered {
            if let Some(id) = id {
                (commands.entity(*entry))
                    .remove::<ButtonId>()
                    .insert(Moved(id.0.clone()));
            }
        }
        commands.entity(overlay).insert((Restyled, Surface::Clear));
    }
}

/// Draws the menu over `overlay`, a button in each slot pressing the entry
/// that fills it, greyed where none does or it's greyed.
fn draw(
    commands: &mut Commands,
    overlay: Entity,
    widget: &Widget,
    offered: &[(Entity, &Entry, Option<&ButtonId>)],
    kit: &mut Kit,
) {
    let stage = commands
        .spawn((
            Stage,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            DespawnOnExit(DRAWN),
            Pickable::IGNORE,
            ChildOf(overlay),
        ))
        .id();
    if let Some(view) = &widget.view {
        laid::elements(commands, stage, view, Rect::SCREEN, kit);
    }
    let at = widget.bounds(Rect::SCREEN);
    for slot in (widget.children.iter()).filter(|c| c.name.as_str().starts_with("Button")) {
        let entry = filling(slot.name.as_str(), offered);
        let id = entry.and_then(|(_, _, id)| *id).map(|id| id.0.clone());
        let said = (slot.name == LEAVE)
            .then(|| entry.map(|(_, e, _)| e.words.as_str()))
            .flatten();
        let named = id.clone().unwrap_or_default();
        let greyed = id.is_none();
        let mut button = laid::saying(commands, stage, (slot, at), &named, greyed, said, kit);
        match entry {
            // Greyed, as ours are, it's nothing the console can press.
            _ if greyed => {
                button.remove::<ButtonId>();
            }
            Some(&(pressed, _, _)) => {
                button.observe(move |_: On<Activate>, mut commands: Commands| {
                    commands.trigger(Activate { entity: pressed });
                });
            }
            None => {}
        }
    }
}

/// Gives the menu back to ours as the original's interface comes down.
pub(super) fn leave(
    mut commands: Commands,
    overlays: Query<(Entity, &Children), With<Restyled>>,
    columns: Query<&Children, With<Entries>>,
    moved: Query<&Moved>,
    mut nodes: Query<&mut Node>,
) {
    for (overlay, children) in &overlays {
        for column in children.iter().filter(|&c| columns.contains(c)) {
            if let Ok(mut node) = nodes.get_mut(column) {
                node.display = Display::Flex;
            }
            for &entry in columns.get(column).into_iter().flatten() {
                if let Ok(Moved(id)) = moved.get(entry) {
                    (commands.entity(entry))
                        .remove::<Moved>()
                        .insert(crate::ui::called(id.clone()));
                }
            }
        }
        (commands.entity(overlay))
            .remove::<Restyled>()
            .insert(Surface::Scrim);
    }
    commands.remove_resource::<Look>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_fills_its_slot_or_else_resigning_does() {
        let (resign, leave) = (
            Entry::new(RESIGN, "Resign"),
            Entry::new(LEAVE, "Abort Mission"),
        );
        let (a, b) = (
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
        );
        let both = [(a, &resign, None), (b, &leave, None)];
        assert_eq!(filling(LEAVE, &both).map(|f| f.0), Some(b));
        assert_eq!(filling(LEAVE, &both[..1]).map(|f| f.0), Some(a));
        assert!(filling("ButtonOptions", &both).is_none());
    }

    #[test]
    fn leaving_gives_the_menu_back_to_our_look() {
        let mut app = App::new();
        app.add_systems(Update, leave);
        let world = app.world_mut();
        let overlay = world.spawn((Overlay, Restyled, Surface::Clear)).id();
        let column = (world.spawn((
            Entries,
            Node {
                display: Display::None,
                ..default()
            },
            ChildOf(overlay),
        )))
        .id();
        let moved = Moved("pause.options".into());
        let entry = world.spawn((moved, ChildOf(column))).id();
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Node>(column).unwrap().display, Display::Flex);
        assert_eq!(world.get::<ButtonId>(entry).unwrap().0, "pause.options");
        assert!(world.get::<Restyled>(overlay).is_none());
        assert_eq!(world.get::<Surface>(overlay), Some(&Surface::Scrim));
    }
}
