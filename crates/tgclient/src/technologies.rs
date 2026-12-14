//! The technology display: a window listing the technologies the player's
//! side holds, one of the [display panels](crate::displays). What it
//! lists is [`Listed`], shared by both interfaces; this is our interface's
//! drawing of it, and the original's is [its own](crate::hud::original).

use std::collections::HashMap;

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use tgdata::Id;

use crate::displays::{self, Contents, Displays, Panel, Window};
use crate::ui::{Font, Hint, ImageCache, Ink, Marked, label};
use crate::{Loaded, Local, Screen, Sim};

const TITLE: &str = "technology_display_Child_text";
/// A line is at least this tall, and its icon this wide.
const LINE: f32 = 20.0;
const ICON: f32 = 16.0;

/// The lines the window lists for the side being viewed, one per grant,
/// brought up to date while it's open, and changed only when they do.
#[derive(Resource, Default)]
pub(crate) struct Listed {
    ids: Vec<Id>,
    pub lines: Vec<Line>,
}

#[cfg(test)]
impl Listed {
    pub(crate) fn of(lines: Vec<Line>) -> Self {
        Listed { ids: vec![], lines }
    }
}

/// A technology as the window lists it.
#[derive(Clone)]
pub(crate) struct Line {
    pub name: String,
    pub icon: Option<Handle<Image>>,
    /// Its tooltip under its name: what it does, then its description.
    pub hint: String,
}

/// How each technology shows in the list, by id, its icon's path for its
/// picture.
#[derive(Resource)]
pub(crate) struct Looks(HashMap<Id, (String, Line)>);

pub struct TechnologyPlugin;

impl Plugin for TechnologyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Match), start)
            .add_systems(OnEnter(crate::hud::modern::DRAWN), spawn)
            .add_systems(
                Update,
                (
                    refresh
                        .after(displays::Keys)
                        .run_if(in_state(Screen::Match))
                        .run_if(resource_exists::<Looks>),
                    draw.after(refresh)
                        .run_if(in_state(crate::hud::modern::DRAWN))
                        .run_if(resource_exists::<Listed>),
                ),
            );
    }
}

fn start(mut commands: Commands, loaded: Res<Loaded>) {
    let game = &loaded.game;
    let looks = game.property_looks();
    let lines = (game.technologies().iter())
        .filter_map(|(id, t)| {
            let look = looks.get(id)?;
            let mut hint = look.lines.join("\n");
            if let Some(d) = &t.description {
                hint = match hint.is_empty() {
                    true => d.clone(),
                    false => format!("{hint}\n\n{d}"),
                };
            }
            let line = Line {
                name: t.name.clone(),
                icon: None,
                hint,
            };
            Some((id.clone(), (look.icon.clone(), line)))
        })
        .collect();
    commands.insert_resource(Looks(lines));
    commands.insert_resource(Listed::default());
}

/// Our interface's window, its list to be drawn.
fn spawn(mut commands: Commands, loaded: Res<Loaded>, displays: Res<Displays>) {
    let strings = loaded.game.strings();
    let said = crate::ui::said(&strings);
    let open = crate::ui::display(displays.is_open(Panel::Technologies));
    let (window, _) = displays::spawn_window(
        &mut commands,
        Window {
            panel: Panel::Technologies,
            title: said(TITLE, "Technology Panel"),
            at: Vec2::new(321.0, 53.0),
            size: Vec2::new(385.0, 513.0),
            pane: true,
        },
    );
    commands
        .entity(window)
        .insert(DespawnOnExit(crate::hud::modern::DRAWN))
        // Up already where it was open in the interface before.
        .entry::<Node>()
        .and_modify(move |mut node| node.display = open);
}

/// Brings the [`Listed`] lines up to date while the window's open: at
/// once on opening, then once a second.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refresh(
    displays: Res<Displays>,
    mut refreshed: bevy::ecs::system::Local<Option<f64>>,
    mut listed: ResMut<Listed>,
    looks: Res<Looks>,
    loaded: Res<Loaded>,
    mut cache: ResMut<ImageCache>,
    mut images: ResMut<Assets<Image>>,
    real: Res<Time<Real>>,
    sim: Res<Sim>,
    local: Res<Local>,
) {
    let now = real.elapsed_secs_f64();
    if !displays.due(Panel::Technologies, &mut refreshed, now) {
        return;
    }
    // A line for each grant, so a technology can show more than once.
    let held = local.0.and_then(|p| sim.0.technologies.get(&p));
    let ids: Vec<Id> = (held.into_iter().flatten())
        .map(|g| &g.technology)
        .filter(|t| looks.0.contains_key(*t))
        .cloned()
        .collect();
    if ids == listed.ids {
        return;
    }
    let lines = (ids.iter())
        .filter_map(|id| {
            let (path, line) = looks.0.get(id)?;
            let icon = cache.get(&loaded.game, &mut images, path);
            Some(Line {
                icon,
                ..line.clone()
            })
        })
        .collect();
    *listed = Listed { ids, lines };
}

/// Draws our window's list afresh whenever the lines change.
fn draw(mut commands: Commands, listed: Res<Listed>, lists: Query<(Entity, Ref<Contents>)>) {
    for (list, contents) in &lists {
        if contents.0 != Panel::Technologies || !(listed.is_changed() || contents.is_added()) {
            continue;
        }
        let mut list = commands.entity(list);
        list.despawn_children();
        list.with_children(|list| {
            for line in &listed.lines {
                list.spawn((
                    Node {
                        min_height: px(LINE),
                        column_gap: px(4),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    Hovered::default(),
                    Marked::plain(line.name.as_str()),
                    Hint(line.hint.clone()),
                ))
                .with_children(|row| {
                    row.spawn((
                        ImageNode::new(line.icon.clone().unwrap_or_default()),
                        Node {
                            width: px(ICON),
                            height: px(ICON),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        Pickable::IGNORE,
                    ));
                    row.spawn(label(line.name.clone(), Font::Small, Ink::Body));
                });
            }
        });
    }
}
