//! The chat bar as the original draws it, from its layout's
//! `GameChatPanel`: the bar's picture, the filter dropdown showing who
//! it's for, the edit box and Send. What it shows and
//! does is the [`Chat`] both interfaces share; this only draws it.

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::text::Font as Face;
use tgdata::widgets::{Rect, Widget};

use super::DRAWN;
use super::laid::{self, Kit, Laid, Stage};
use super::lettering::Letters;
use crate::chat::{self, Chat, Words};
use crate::messages::MessageLog;
use crate::{Leaders, Loaded, Local, Sim};

const WIDGET: &str = "GameChatPanel";
const FILTER: &str = "FilterDropdown";
/// The dropdown's choice as it shows closed, and the button opening it.
const FILTER_SHOWN: &str = "SelectedItem";
const FILTER_OPEN: &str = "OpenButton";
const EDIT_BOX: &str = "ChatEditbox";
const EDIT_LABEL: &str = "Label";
const SEND: &str = "SendChatButton";

/// The bar, shown while the chat's open.
#[derive(Component)]
pub(super) struct Bar;

/// Where the bar names who it's for.
#[derive(Component)]
pub(super) struct Shown;

/// Where the bar shows what's typed.
#[derive(Component)]
pub(super) struct Typed;

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    sim: Res<Sim>,
    local: Res<Local>,
    mut images: ResMut<Assets<Image>>,
    mut faces: ResMut<Assets<Face>>,
    formats: Res<CompressedImageFormatSupport>,
    mut letters: ResMut<Letters>,
) {
    let game = &loaded.game;
    let widgets = game.game_widgets();
    let Some(widget) = widgets.iter().find(|w| w.name == WIDGET) else {
        return;
    };
    let skin = super::skin(game, &sim, &local);
    let strings = game.strings();
    let mut pictures = super::Pictures::new(game, skin.as_ref(), &mut images, formats.0);
    let mut kit = Kit {
        pictures: &mut pictures,
        letters: &mut letters,
        faces: &mut faces,
        strings: &strings,
    };
    let bar = commands
        .spawn((
            Bar,
            Stage,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                ..default()
            },
            GlobalZIndex(crate::ui::layer::DIALOG),
            DespawnOnExit(DRAWN),
            Pickable::IGNORE,
        ))
        .id();
    let at = widget.bounds(Rect::SCREEN);
    // Clicks on the bar aren't the map's.
    commands.spawn((
        Laid::over(at, Vec2::ZERO),
        Node::default(),
        crate::ui::Blocks,
        ChildOf(bar),
    ));
    if let Some(view) = &widget.view {
        laid::elements(&mut commands, bar, view, Rect::SCREEN, &mut kit);
    }
    for child in &widget.children {
        if child.name == FILTER {
            filter(&mut commands, bar, child, at, &mut kit);
        } else if child.name == EDIT_BOX {
            let label = child.child(EDIT_LABEL);
            if let Some(holder) =
                label.and_then(|l| words(&mut commands, bar, l, child.bounds(at), &mut kit))
            {
                commands.entity(holder).insert(Typed);
            }
        } else if child.name == SEND {
            laid::button(
                &mut commands,
                bar,
                (child, at),
                "chat.send",
                false,
                &mut kit,
            )
            .observe(chat::send_pressed);
        }
        // Its buddy list button is left out: the list was the online
        // service's, which this project doesn't offer.
    }
}

/// The filter dropdown, shut: who the bar's for, and the button stepping
/// on to the next choice.
fn filter(commands: &mut Commands, bar: Entity, dropdown: &Widget, within: Rect, kit: &mut Kit) {
    let at = dropdown.bounds(within);
    if let Some(view) = &dropdown.view {
        laid::elements(commands, bar, view, within, kit);
    }
    if let Some(shown) = dropdown.child(FILTER_SHOWN) {
        if let Some(view) = &shown.view {
            laid::elements(commands, bar, view, at, kit);
        }
        if let Some(holder) = words(commands, bar, shown, at, kit) {
            commands.entity(holder).insert(Shown);
        }
    }
    if let Some(open) = dropdown.child(FILTER_OPEN) {
        laid::button(commands, bar, (open, at), "chat.filter", false, kit)
            .observe(chat::next_filter);
    }
}

/// A label widget's words, empty until filled in, placed `within` its
/// parent's bounds on one line, clipped to them. Words too long for them
/// show their end, as an edit box scrolls to what's being typed. Gives
/// the node whose child holds them.
fn words(
    commands: &mut Commands,
    bar: Entity,
    label: &Widget,
    within: Rect,
    kit: &mut Kit,
) -> Option<Entity> {
    let part = label.label_part()?;
    let at = part.bounds.place(label.bounds(within));
    let font = kit.font(part);
    let clip = commands
        .spawn((
            Laid::over(at, Vec2::ZERO),
            Node {
                justify_content: JustifyContent::End,
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(bar),
        ))
        .id();
    // At least as wide as the box, so short words start at its left.
    let line = commands
        .spawn((
            Node {
                min_width: percent(100),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(clip),
        ))
        .id();
    let colour = Color::srgb_from_array(part.colour);
    commands.spawn((
        kit.letters.text(&font, "", colour),
        TextLayout::new(Justify::Left, LineBreak::NoWrap),
        ChildOf(line),
    ));
    Some(line)
}

/// Shows the bar while the chat's open, naming who it's for and what's
/// typed.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    chat: Res<Chat>,
    words: Res<Words>,
    sim: Res<Sim>,
    leaders: Res<Leaders>,
    log: Res<MessageLog>,
    mut bars: Query<(&mut Node, Ref<Bar>)>,
    shown: Query<&Children, With<Shown>>,
    typed: Query<&Children, With<Typed>>,
    mut texts: Query<&mut Text>,
) {
    let added = bars.iter().any(|(_, bar)| bar.is_added());
    if !chat.is_changed() && !added {
        return;
    }
    for (mut node, _) in &mut bars {
        let display = crate::ui::display(chat.is_open());
        if node.display != display {
            node.display = display;
        }
    }
    let mut fill = |holders: Vec<&Children>, words: String| {
        for &text in holders.into_iter().flatten() {
            if let Ok(mut text) = texts.get_mut(text)
                && text.0 != words
            {
                text.0 = words.clone();
            }
        }
    };
    fill(
        shown.iter().collect(),
        chat.shown(&words, &sim.0, &leaders, &log),
    );
    fill(typed.iter().collect(), chat.typed());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_shows_while_open_naming_who_its_for_and_whats_typed() {
        let mut app = App::new();
        app.insert_resource(Chat::default())
            .insert_resource(Words::default())
            .insert_resource(Sim(crate::orders::testing::fresh()))
            .insert_resource(crate::messages::testing::log())
            .init_resource::<Leaders>()
            .add_systems(Update, show);
        let world = app.world_mut();
        let bar = world.spawn((Bar, Node::default())).id();
        let shown = world.spawn(Shown).id();
        let shown_text = world.spawn((Text::default(), ChildOf(shown))).id();
        let typed = world.spawn(Typed).id();
        let typed_text = world.spawn((Text::default(), ChildOf(typed))).id();
        app.update();
        let display = |app: &App| app.world().get::<Node>(bar).unwrap().display;
        assert_eq!(display(&app), Display::None);
        app.insert_resource(Chat::opened());
        app.update();
        assert_eq!(display(&app), Display::Flex);
        let text = |app: &App, e| app.world().get::<Text>(e).unwrap().0.clone();
        assert_eq!(text(&app, shown_text), "All");
        assert_eq!(text(&app, typed_text), "_");
    }
}
