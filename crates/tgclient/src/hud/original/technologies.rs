//! The Technology window as the original draws it, from its layout's
//! `TechnologyDisplay`: its frame, title and list box, the list scrolling
//! within it, and its two close buttons. What it lists is [`Listed`];
//! the object display spec's technology display says how each line's
//! laid out, and its tooltip goes in the game screen's anchored pane.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use tgdata::widgets::{Rect, Widget};

use super::laid::{self, Kit};
use super::lettering::Letters;
use super::{Drawing, Frame, windows};
use crate::Loaded;
use crate::displays::{Displays, Panel, PanelWindow};
use crate::technologies::Listed;
use crate::ui::{Docks, Hint, Marked};

const WIDGET: &str = "TechnologyDisplay";
/// The line each technology's drawn as, and its parts.
const LINE: &str = "Technology";
const LINE_ICON: &str = "Icon";
const LINE_NAME: &str = "Name";
const PANEL: Panel = Panel::Technologies;

/// The window's column of lines.
#[derive(Component)]
pub struct List;

/// What each line's drawn with, read from the layout.
#[derive(Resource)]
pub struct Lines {
    /// Where in a line its icon goes.
    icon: Rect,
    /// Where in a line its name goes, and in what font and colour.
    name: Option<(Rect, String, Color)>,
}

pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    mut drawing: Drawing,
    displays: Res<Displays>,
    frames: Query<&Docks, With<Frame>>,
) {
    let widgets = loaded.game.game_widgets();
    let Some(widget) = widgets.iter().find(|w| w.name == WIDGET) else {
        return;
    };
    drawing.draw(|kit| {
        // Up already where it was open in the interface before.
        let display = crate::ui::display(displays.is_open(PANEL));
        let mut window = windows::window(&mut commands, widget, display, kit);
        window.insert(PanelWindow(PANEL));
        // Its lines' tooltips are said where the game screen's are.
        if let Ok(docks) = frames.single() {
            window.insert(Docks(docks.0));
        }
        let window = window.id();
        let at = widget.bounds(Rect::SCREEN);
        let column = laid::scrolling(&mut commands, window, widget, at, kit.pictures);
        commands.entity(column).insert(List);
        let width = laid::items(widget, at).width();
        for child in &widget.children {
            if child.name == LINE {
                commands.insert_resource(line_look(child, width, kit));
            } else {
                windows::close(&mut commands, window, (child, at), PANEL, kit);
            }
        }
    });
}

/// How `line` draws each technology, in a list `width` across.
fn line_look(line: &Widget, width: f32, kit: &mut Kit) -> Lines {
    let row = Rect {
        left: 0.0,
        top: 0.0,
        right: width,
        bottom: laid::ROW,
    };
    let icon = line.child(LINE_ICON).map_or(row, |i| i.bounds(row));
    let name = line.child(LINE_NAME).and_then(|name| {
        let part = name.label_part()?;
        let at = part.bounds.place(name.bounds(row));
        Some((at, kit.font(part), Color::srgb_from_array(part.colour)))
    });
    Lines { icon, name }
}

/// Draws the window's list afresh whenever the lines change.
pub(super) fn draw(
    mut commands: Commands,
    listed: Res<Listed>,
    look: Res<Lines>,
    letters: Res<Letters>,
    lists: Query<(Entity, Ref<List>)>,
) {
    for (column, list) in &lists {
        if !listed.is_changed() && !list.is_added() {
            continue;
        }
        commands.entity(column).despawn_children();
        for line in &listed.lines {
            let words = (look.name.as_ref())
                .map(|(at, font, colour)| (*at, font.as_str(), line.name.clone(), *colour));
            let icon = Some((look.icon, line.icon.clone()));
            let row = laid::line(&mut commands, column, 0.0, icon, words, &letters);
            commands.entity(row).insert((
                Pickable::default(),
                Hovered::default(),
                Marked::plain(line.name.as_str()),
                Hint(line.hint.clone()),
            ));
        }
    }
}

/// Takes down what [`spawn`] read.
pub(super) fn leave(mut commands: Commands) {
    commands.remove_resource::<Lines>();
}

#[cfg(test)]
mod tests {
    use crate::technologies::Line;

    use super::*;

    #[test]
    fn lists_a_line_per_grant_each_with_its_tooltip() {
        let mut app = App::new();
        let line = |name: &str| Line {
            name: name.into(),
            icon: None,
            hint: format!("{name} hint"),
        };
        let names = ["Diesel Engines", "Supply Drop", "Diesel Engines"];
        app.insert_resource(Listed::of(names.map(line).to_vec()))
            .insert_resource(Lines {
                icon: Rect {
                    left: 5.0,
                    top: 5.0,
                    right: 21.0,
                    bottom: 21.0,
                },
                name: Some((
                    Rect {
                        left: 25.0,
                        top: 5.0,
                        right: 259.0,
                        bottom: 20.0,
                    },
                    "tiny".into(),
                    Color::WHITE,
                )),
            })
            .init_resource::<Letters>()
            .add_systems(Update, draw);
        let column = app.world_mut().spawn((List, Node::default())).id();
        app.update();
        let world = app.world_mut();
        let rows = world.get::<Children>(column).unwrap().to_vec();
        let said: Vec<(String, String)> = rows
            .into_iter()
            .map(|row| {
                let parts = world.get::<Children>(row).unwrap().to_vec();
                let holder = world.get::<Children>(parts[1]).unwrap()[0];
                let text = world.get::<Text>(holder).unwrap().0.clone();
                (text, world.get::<Hint>(row).unwrap().0.clone())
            })
            .collect();
        let expected = names.map(|n| (n.to_string(), format!("{n} hint")));
        assert_eq!(said, expected);
    }
}
