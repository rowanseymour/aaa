//! The Objectives window: the side's primary and secondary objectives,
//! each behind a box showing how it stands, one of the [display
//! panels](crate::displays). `docs/spec/objectives.toml` is what it's built to.
//! What it lists is [`Listed`], shared by both interfaces; this is our
//! interface's drawing of it, and the original's is
//! [its own](crate::hud::original).

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::ui_widgets::ScrollArea;
use tgsim::{Objective, Standing};

use crate::displays::{self, Displays, Panel, Window};
use crate::ui::{Font, Ink, coloured, label};
use crate::{Loaded, Local, Screen, Sim};

const BOX: f32 = 20.0;
/// Between a line's box and its text, and between lines.
const BOX_GAP: f32 = 3.0;
const LINE_GAP: f32 = 2.0;

/// The lines the window lists for the side being viewed, brought up to
/// date while it's open, and changed only when they do.
#[derive(Resource)]
pub(crate) struct Listed {
    pub lines: Vec<Objective>,
    /// The line a side with no objectives is shown.
    defeat_all: String,
}

#[cfg(test)]
impl Listed {
    pub(crate) fn of(lines: Vec<Objective>) -> Self {
        Listed {
            lines,
            defeat_all: String::new(),
        }
    }
}

/// One of our window's two lists, primary or not.
#[derive(Component)]
struct List(bool);

/// What our window's lines are drawn with: each state's text colour and
/// box, in [`State`] order.
#[derive(Resource)]
struct Look([(Color, Handle<Image>); 4]);

pub struct ObjectivesPlugin;

impl Plugin for ObjectivesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Match), start)
            .add_systems(OnEnter(crate::hud::modern::DRAWN), spawn)
            .add_systems(
                Update,
                (
                    refresh
                        .after(displays::Keys)
                        .run_if(in_state(Screen::Match))
                        .run_if(resource_exists::<Listed>),
                    draw.after(refresh)
                        .run_if(in_state(crate::hud::modern::DRAWN))
                        .run_if(resource_exists::<Look>),
                ),
            );
    }
}

fn start(mut commands: Commands, loaded: Res<Loaded>) {
    let strings = loaded.game.strings();
    let said = crate::ui::said(&strings);
    commands.insert_resource(Listed {
        lines: Vec::new(),
        defeat_all: said("objective_defeat_all_enemies", "Defeat all enemies"),
    });
}

/// Our interface's window, its two lists to be drawn.
fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    mut images: ResMut<Assets<Image>>,
    formats: Res<CompressedImageFormatSupport>,
    displays: Res<Displays>,
) {
    let game = &loaded.game;
    let strings = game.strings();
    let said = crate::ui::said(&strings);
    let looks = game.objective_looks();
    let states = [
        looks.required,
        looks.optional,
        looks.completed,
        looks.failed,
    ]
    .map(|look| {
        let path = look.icon.as_deref();
        let image = path.and_then(|path| crate::ui::read_image(game, path, formats.0));
        (
            Color::srgb_from_array(look.colour),
            image.map(|i| images.add(i)).unwrap_or_default(),
        )
    });
    let open = crate::ui::display(displays.is_open(Panel::Objectives));
    let (window, contents) = displays::spawn_window(
        &mut commands,
        Window {
            panel: Panel::Objectives,
            title: said("objectives_display_Child_text", "Objectives"),
            at: Vec2::new(321.0, 53.0),
            size: Vec2::new(385.0, 513.0),
            pane: false,
        },
    );
    commands
        .entity(window)
        .insert(DespawnOnExit(crate::hud::modern::DRAWN))
        // Up already where it was open in the interface before.
        .entry::<Node>()
        .and_modify(move |mut node| node.display = open);
    let headings = [
        (said("objectives_display_Child_text_2", "Primary"), true),
        (said("objectives_display_Child_text_3", "Secondary"), false),
    ];
    for (heading, primary) in headings {
        let half = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_height: px(0),
                    row_gap: px(4),
                    ..default()
                },
                ChildOf(contents),
            ))
            .id();
        commands.spawn((label(heading, Font::Hud, Ink::Body), ChildOf(half)));
        commands.spawn((
            List(primary),
            ScrollArea,
            displays::pane(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0),
                row_gap: px(LINE_GAP),
                overflow: Overflow::scroll_y(),
                ..default()
            }),
            ScrollPosition::default(),
            ChildOf(half),
        ));
    }
    commands.insert_resource(Look(states));
}

/// What the window lists for a side holding `held`: those, or the line a
/// side with none is shown.
fn listed(held: &[Objective], defeat_all: &str) -> Vec<Objective> {
    match held.is_empty() {
        true => vec![Objective {
            name: String::new(),
            text: defeat_all.to_string(),
            primary: true,
            standing: Standing::Active,
        }],
        false => held.to_vec(),
    }
}

/// The states an objective is drawn in, as the layout names them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    Required,
    Optional,
    Completed,
    Failed,
}

pub(crate) fn state(objective: &Objective) -> State {
    match objective.standing {
        Standing::Active if objective.primary => State::Required,
        Standing::Active => State::Optional,
        Standing::Completed => State::Completed,
        Standing::Failed => State::Failed,
    }
}

/// Brings the [`Listed`] lines up to date while the window's open: at
/// once on opening, then once a second.
pub(crate) fn refresh(
    displays: Res<Displays>,
    mut refreshed: bevy::ecs::system::Local<Option<f64>>,
    mut shown: ResMut<Listed>,
    real: Res<Time<Real>>,
    sim: Res<Sim>,
    local: Res<Local>,
) {
    let now = real.elapsed_secs_f64();
    if !displays.due(Panel::Objectives, &mut refreshed, now) {
        return;
    }
    let held = local.0.and_then(|p| sim.0.objectives.get(&p));
    let lines = listed(held.map_or(&[][..], |h| &h.0[..]), &shown.defeat_all);
    if shown.lines != lines {
        shown.lines = lines;
    }
}

/// Draws our window's lists afresh whenever the lines change.
fn draw(
    mut commands: Commands,
    listed: Res<Listed>,
    look: Res<Look>,
    lists: Query<(Entity, Ref<List>)>,
) {
    for (list, added) in &lists {
        if !listed.is_changed() && !added.is_added() {
            continue;
        }
        let primary = added.0;
        let mut list = commands.entity(list);
        list.despawn_children();
        list.with_children(|list| {
            for objective in listed.lines.iter().filter(|o| o.primary == primary) {
                let (colour, boxed) = look.0[state(objective) as usize].clone();
                list.spawn(Node {
                    column_gap: px(BOX_GAP),
                    align_items: AlignItems::FlexStart,
                    ..default()
                })
                .with_children(|line| {
                    line.spawn((
                        ImageNode::new(boxed),
                        Node {
                            width: px(BOX),
                            height: px(BOX),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                    line.spawn((
                        coloured(objective.text.clone(), Font::Small, colour),
                        Node {
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            min_height: px(BOX),
                            ..default()
                        },
                    ));
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn objective(text: &str, primary: bool, standing: Standing) -> Objective {
        Objective {
            name: text.into(),
            text: text.into(),
            primary,
            standing,
        }
    }

    #[test]
    fn a_side_with_none_is_told_to_defeat_all_enemies() {
        let lines = listed(&[], "Defeat all enemies");
        assert_eq!(lines.len(), 1);
        assert!(lines[0].primary && lines[0].standing == Standing::Active);
        let held = [objective("1. Capture Maleme.", true, Standing::Active)];
        assert_eq!(listed(&held, "Defeat all enemies"), held);
    }

    #[test]
    fn active_ones_are_drawn_by_kind_and_settled_ones_by_outcome() {
        let drawn = |primary, standing| state(&objective("a", primary, standing));
        assert_eq!(drawn(true, Standing::Active), State::Required);
        assert_eq!(drawn(false, Standing::Active), State::Optional);
        assert_eq!(drawn(false, Standing::Completed), State::Completed);
        assert_eq!(drawn(true, Standing::Failed), State::Failed);
    }
}
