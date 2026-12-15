//! The Objectives window as the original draws it, from its layout's
//! `ObjectivesDisplay`: its frame, title and headings, a scrolling list box
//! for each of primary and secondary objectives, and its two close
//! buttons. What it lists is [`Listed`]; `docs/spec/objectives.toml` says
//! how each line's laid out and coloured.

use bevy::prelude::*;
use tgdata::widgets::{Rect, Widget};

use super::laid::{self, Kit};
use super::lettering::Letters;
use super::{Drawing, windows};
use crate::Loaded;
use crate::displays::{Displays, Panel, PanelWindow};
use crate::objectives::{Listed, state};

const WIDGET: &str = "ObjectivesDisplay";
/// The list boxes, each with whether it holds the primary objectives.
const LISTS: [(&str, bool); 2] = [("ObjectivesRequired", true), ("ObjectivesOptional", false)];
/// The line each objective's drawn as, and its parts.
const LINE: &str = "ObjectiveWidget";
const LINE_ICON: &str = "Icon";
const LINE_TEXT: &str = "Text";
const PANEL: Panel = Panel::Objectives;

/// One of the window's list boxes' columns of lines, and how far below
/// the column's top its first line goes.
#[derive(Component)]
pub struct List {
    primary: bool,
    first: f32,
}

/// What each line's drawn with, read from the layout.
#[derive(Resource)]
pub struct Lines {
    /// Where in a line its box goes.
    icon: Rect,
    /// Where in a line its words go, and in what font.
    text: Option<(Rect, String)>,
    /// Between one line and the next.
    separation: f32,
    /// Each state's text colour and box, in [`State`](crate::objectives::State) order.
    states: [(Color, Option<Handle<Image>>); 4],
}

pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    mut drawing: Drawing,
    displays: Res<Displays>,
) {
    let widgets = loaded.game.game_widgets();
    let Some(widget) = widgets.iter().find(|w| w.name == WIDGET) else {
        return;
    };
    let lines = drawing.draw(|kit| {
        // Up already where it was open in the interface before.
        let display = crate::ui::display(displays.is_open(PANEL));
        let window = (windows::window(&mut commands, widget, display, kit))
            .insert(PanelWindow(PANEL))
            .id();
        let at = widget.bounds(Rect::SCREEN);
        let offset = widget.fields.number("vertical_offset").unwrap_or(0.0);
        let mut lines = None;
        for child in &widget.children {
            let child_at = child.bounds(at);
            if let Some(&(_, primary)) = LISTS.iter().find(|(name, _)| child.name == *name) {
                if let Some(view) = &child.view {
                    laid::elements(&mut commands, window, view, at, kit);
                }
                let column = laid::scrolling(&mut commands, window, child, child_at, kit.pictures);
                let first = offset - (laid::items(child, child_at).top - child_at.top);
                commands.entity(column).insert(List {
                    primary,
                    first: first.max(0.0),
                });
            } else if child.name == LINE {
                lines = Some(line_look(widget, child, kit));
            } else {
                windows::close(&mut commands, window, (child, at), PANEL, kit);
            }
        }
        lines
    });
    if let Some(lines) = lines.flatten() {
        commands.insert_resource(lines);
    }
}

/// How the window's `line` draws each objective.
fn line_look(window: &Widget, line: &Widget, kit: &mut Kit) -> Lines {
    let row = Rect {
        left: 0.0,
        top: 0.0,
        right: line.bounds(window.bounds(Rect::SCREEN)).width(),
        bottom: laid::ROW,
    };
    let icon = line.child(LINE_ICON).map_or(row, |i| i.bounds(row));
    let text = line.child(LINE_TEXT).and_then(|text| {
        let part = text.label_part()?;
        Some((part.bounds.place(text.bounds(row)), kit.font(part)))
    });
    let looks = kit.pictures.game.objective_looks();
    let states = [
        looks.required,
        looks.optional,
        looks.completed,
        looks.failed,
    ]
    .map(|look| {
        let image = (look.icon.as_deref()).and_then(|p| kit.pictures.sized(p));
        (Color::srgb_from_array(look.colour), image.map(|(i, _)| i))
    });
    Lines {
        icon,
        text,
        separation: window.fields.number("separation").unwrap_or(0.0),
        states,
    }
}

/// Draws the window's lists afresh whenever the lines change.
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
        let shown = listed.lines.iter().filter(|o| o.primary == list.primary);
        for (i, objective) in shown.enumerate() {
            let (colour, image) = look.states[state(objective) as usize].clone();
            let margin = if i == 0 { list.first } else { look.separation };
            let words = (look.text.as_ref())
                .map(|(at, font)| (*at, font.as_str(), objective.text.clone(), colour));
            let icon = Some((look.icon, image));
            laid::line(&mut commands, column, margin, icon, words, &letters);
        }
    }
}

/// Takes down what [`spawn`] read.
pub(super) fn leave(mut commands: Commands) {
    commands.remove_resource::<Lines>();
}

#[cfg(test)]
mod tests {
    use crate::hud::original::laid::Laid;
    use tgsim::{Objective, Standing};

    use super::*;

    fn objective(text: &str, primary: bool) -> Objective {
        Objective {
            name: text.into(),
            text: text.into(),
            primary,
            standing: Standing::Active,
        }
    }

    #[test]
    fn each_box_lists_its_own_kind_the_first_below_its_top() {
        let mut app = App::new();
        let lines = ["1. Take Maleme.", "2. Take Retimo.", "3. Take Suda."];
        let listed = Listed::of(vec![
            objective(lines[0], true),
            objective(lines[2], false),
            objective(lines[1], true),
        ]);
        let row = Rect {
            left: 37.0,
            top: 2.0,
            right: 327.0,
            bottom: 20.0,
        };
        app.insert_resource(listed)
            .insert_resource(Lines {
                icon: Rect {
                    left: 14.0,
                    top: 0.0,
                    right: 34.0,
                    bottom: 20.0,
                },
                text: Some((row, "tiny".into())),
                separation: 2.0,
                states: std::array::from_fn(|_| (Color::WHITE, None)),
            })
            .init_resource::<Letters>()
            .add_systems(Update, draw);
        let list = |app: &mut App, primary| {
            let list = List {
                primary,
                first: 5.0,
            };
            app.world_mut().spawn((list, Node::default())).id()
        };
        let (primary, secondary) = (list(&mut app, true), list(&mut app, false));
        app.update();
        let world = app.world_mut();
        let said = |world: &mut World, column| -> Vec<(f32, String)> {
            let rows = world.get::<Children>(column).map_or(vec![], |c| c.to_vec());
            rows.into_iter()
                .map(|row| {
                    let margin = world.get::<Laid>(row).unwrap().margin.y;
                    let parts = world.get::<Children>(row).unwrap().to_vec();
                    let holder = world.get::<Children>(parts[1]).unwrap()[0];
                    (margin, world.get::<Text>(holder).unwrap().0.clone())
                })
                .collect()
        };
        assert_eq!(
            said(world, primary),
            [(5.0, lines[0].to_string()), (2.0, lines[1].to_string())]
        );
        assert_eq!(said(world, secondary), [(5.0, lines[2].to_string())]);
    }
}
