//! A campaign mission's debriefing as the original interface draws it,
//! from its layout, fitted to the window at the layouts' 4:3 shape.
//! `docs/spec/campaigns.toml` says what it shows, under "Debriefing".

use std::collections::HashMap;

use bevy::image::CompressedImageFormats;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::Font as Face;
use bevy::ui::{InteractionDisabled, RelativeCursorPosition, ScrollPosition};
use bevy::ui_widgets::{Activate, Button, ScrollArea};
use tgdata::widgets::{Rect, Tiles, ViewElement, Widget};
use tgsim::Standing;

use super::{Debrief, Debriefed};
use crate::Screen;
use crate::campaigns::Playing;
use crate::hud::original::lettering::{LayoutScale, Letters, PLAIN};

/// The layout file, and the block holding the screen's own settings.
const FILE: &str = "UI/Menus/debriefing.tgi";
const INTERFACE: &str = "DebriefingInterface";

/// The backdrop's decals, each with the corner its picture is named for.
const BACKDROP: [(&str, &str); 4] = [
    ("TopLeftMissionStatusDecal", "top_left"),
    ("TopRightMissionStatusDecal", "top_right"),
    ("BottomLeftMissionStatusDecal", "bottom_left"),
    ("BottomRightMissionStatusDecal", "bottom_right"),
];

const TITLE: &str = "MissionNameLabel";
const STATUS: &str = "MissionStatusPanel";
const STATUS_LABEL: &str = "MissionStatusLabel";
/// The objective boxes, each under its heading.
const OBJECTIVES: [(&str, &str, bool); 2] = [
    ("PrimaryObjectivesLabel", "PrimaryObjectivesPanel", true),
    (
        "SecondaryObjectivesLabel",
        "SecondaryObjectivesPanel",
        false,
    ),
];
const ITEMS: &str = "ItemPanel";
const SCROLL_BAR: &str = "ScrollBar";
const SLOT: &str = "Slot";
const SLOT_NAME: &str = "NameLabel";
const SLOT_ICON: &str = "StatusIcon";

/// The buttons, by what each does.
const SAVE_FILM: &str = "SaveFilmButton";
const SCORE: &str = "ScoringButton";
const REPLAY: &str = "ReplayButton";
const NEXT: &str = "PlayNextButton";
const EXIT: &str = "ExitButton";

/// How far one press of a scroll bar's arrow scrolls, a row's height.
const ROW: f32 = 20.0;

/// The layouts' screen, fitted to what the [`Drawer`] draws to.
#[derive(Component)]
pub(super) struct Stage;

/// The camera the screen is drawn by.
#[derive(Component)]
pub(super) struct Drawer;

/// A node's place and size in the layouts' pixels, within its parent,
/// kept to the [`LayoutScale`].
#[derive(Component, Clone, Copy, Default)]
pub(super) struct Laid {
    at: Option<Vec2>,
    width: Option<f32>,
    height: Option<f32>,
    min_height: Option<f32>,
    /// Space before it across and down.
    margin: Vec2,
}

impl Laid {
    /// Covering `at`, placed from the corner `from`.
    fn over(at: Rect, from: Vec2) -> Laid {
        Laid {
            at: Some(Vec2::new(at.left, at.top) - from),
            width: Some(at.width()),
            height: Some(at.height()),
            ..default()
        }
    }
}

/// A picture repeated across its node at the layouts' size.
#[derive(Component)]
pub(super) struct Tiling;

/// One of a button's pictures, drawn while all the states its elements
/// name hold.
#[derive(Component)]
pub(super) struct Look(Vec<ViewElement>);

/// A button's words, and their colour normally and while it's disabled.
#[derive(Component)]
pub(super) struct Words {
    colour: Color,
    disabled: Color,
}

/// A box that scrolls, its bar and how far the bar's grip can travel.
#[derive(Component)]
pub(super) struct Scrolled {
    bar: Entity,
    grip: Entity,
    /// The grip's top at either end of its travel, in layout pixels.
    travel: [f32; 2],
}

/// A scroll bar's arrow, scrolling its box by `by` layout pixels.
#[derive(Component)]
pub(super) struct Arrow {
    area: Entity,
    by: f32,
}

/// The pictures read so far, by archive path.
struct Pictures<'a> {
    game: &'a tgdata::GameData,
    images: &'a mut Assets<Image>,
    formats: CompressedImageFormats,
    known: HashMap<String, Option<(Handle<Image>, UVec2)>>,
}

impl Pictures<'_> {
    fn get(&mut self, path: &str) -> Option<(Handle<Image>, UVec2)> {
        if let Some(known) = self.known.get(path) {
            return known.clone();
        }
        let read = crate::ui::read_image(self.game, path, self.formats).map(|image| {
            let size = image.size();
            (self.images.add(image), size)
        });
        self.known.insert(path.to_string(), read.clone());
        read
    }
}

/// What the debriefing's buttons do, and which it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shown {
    Enabled,
    Disabled,
    Hidden,
}

/// How each button is shown, by its widget's name: Next Mission only when
/// there's one to go on to, and Score and Save Film as the
/// `debriefing-score-and-film` divergence has them.
pub(super) fn shown(button: &str, next: bool) -> Shown {
    match button {
        NEXT if !next => Shown::Hidden,
        SAVE_FILM => Shown::Hidden,
        SCORE => Shown::Disabled,
        _ => Shown::Enabled,
    }
}

/// The backdrop picture for a corner, won or not, as the screen's settings
/// name it.
pub(super) fn backdrop_key(corner: &str, won: bool) -> String {
    format!("decal_{corner}_{}", if won { "won" } else { "lost" })
}

/// The icon field for an objective as it stood at the end: one still
/// active counts as failed.
pub(super) fn icon_key(standing: Standing) -> &'static str {
    match standing {
        Standing::Completed => "icon_completed",
        _ => "icon_failed",
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn(
    commands: &mut Commands,
    debrief: &Debrief,
    debriefed: &Debriefed,
    game: &tgdata::GameData,
    images: &mut Assets<Image>,
    faces: &mut Assets<Face>,
    formats: CompressedImageFormats,
) {
    let widgets = game.menu_widgets(FILE);
    let named = |name: &str| widgets.iter().find(|w| w.name == name);
    let strings = game.strings();
    let mut pictures = Pictures {
        game,
        images,
        formats,
        known: HashMap::new(),
    };
    let mut letters = Letters::default();
    commands.spawn((Camera2d, Drawer, DespawnOnExit(Screen::Debriefing)));
    let window = commands
        .spawn((
            DespawnOnExit(Screen::Debriefing),
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .id();
    let stage = commands
        .spawn((
            Stage,
            Node {
                position_type: PositionType::Absolute,
                overflow: Overflow::clip(),
                ..default()
            },
            ChildOf(window),
        ))
        .id();
    let origin = Vec2::ZERO;

    let settings = named(INTERFACE).map(|w| &w.fields);
    for (name, corner) in BACKDROP {
        let Some(widget) = named(name) else {
            continue;
        };
        let path = settings.and_then(|s| s.image(&backdrop_key(corner, debrief.won)));
        if let Some((image, _)) = path.and_then(|p| pictures.get(&p)) {
            commands.spawn((
                Laid::over(widget.bounds(Rect::SCREEN), origin),
                Node::default(),
                ImageNode::new(image).with_mode(NodeImageMode::Stretch),
                Pickable::IGNORE,
                ChildOf(stage),
            ));
        }
    }

    let mut label =
        |commands: &mut Commands, parent: Entity, at: Laid, part: &ViewElement, words: String| {
            let font = part.font.as_deref().unwrap_or(PLAIN);
            letters.read(game, faces, font);
            let holder = commands
                .spawn((at, Node::default(), Pickable::IGNORE, ChildOf(parent)))
                .id();
            commands.spawn((
                letters.text(font, &words, Color::srgb_from_array(part.colour)),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                ChildOf(holder),
            ));
            holder
        };

    // In the layout's order, each over those before, then the buttons.
    for widget in widgets.iter() {
        let name = widget.name.as_str();
        let at = widget.bounds(Rect::SCREEN);
        if name == TITLE {
            if let Some(part) = widget.label_part() {
                let words = debriefed.name.clone();
                label(
                    commands,
                    stage,
                    Laid::over(part.bounds.place(at), origin),
                    part,
                    words,
                );
            }
        } else if name == STATUS {
            panel(commands, stage, widget, &mut pictures);
            let Some(items) = widget.find(ITEMS) else {
                continue;
            };
            let content = scrolling(commands, stage, widget, at, &mut pictures);
            let Some(status) = items.find(STATUS_LABEL) else {
                continue;
            };
            let Some(part) = status.label_part() else {
                continue;
            };
            let within = items.bounds(viewport(widget, at));
            let width = part.bounds.place(status.bounds(within)).width();
            let laid = Laid {
                width: Some(width),
                ..default()
            };
            label(commands, content, laid, part, debriefed.said.clone());
        } else if OBJECTIVES.iter().any(|(heading, ..)| *heading == name) {
            if let Some(part) = widget.label_part() {
                let words = strings.localized(part.text.as_deref().unwrap_or_default());
                label(
                    commands,
                    stage,
                    Laid::over(part.bounds.place(at), origin),
                    part,
                    words,
                );
            }
        } else if let Some((_, _, primary)) = OBJECTIVES.iter().find(|(_, p, _)| *p == name) {
            panel(commands, stage, widget, &mut pictures);
            let content = scrolling(commands, stage, widget, at, &mut pictures);
            let Some(slot) = widget.child(SLOT) else {
                continue;
            };
            let name_part = slot
                .child(SLOT_NAME)
                .and_then(|n| Some((n, n.label_part()?)));
            let icon = slot.child(SLOT_ICON);
            let slot_at = Rect {
                left: 0.0,
                top: 0.0,
                right: at.width(),
                bottom: ROW,
            };
            for objective in super::debriefed(&debrief.objectives, *primary) {
                let row = commands
                    .spawn((
                        Laid {
                            min_height: Some(ROW),
                            ..default()
                        },
                        Node {
                            align_items: AlignItems::Start,
                            ..default()
                        },
                        Pickable::IGNORE,
                        ChildOf(content),
                    ))
                    .id();
                let mut across = 0.0;
                if let Some(icon) = icon {
                    let icon_at = icon.bounds(slot_at);
                    let path = widget.fields.image(icon_key(objective.standing));
                    let node = commands
                        .spawn((
                            Laid {
                                width: Some(icon_at.width()),
                                height: Some(icon_at.height()),
                                margin: Vec2::new(icon_at.left, icon_at.top),
                                ..default()
                            },
                            Node {
                                flex_shrink: 0.0,
                                ..default()
                            },
                            Pickable::IGNORE,
                            ChildOf(row),
                        ))
                        .id();
                    if let Some((image, _)) = path.and_then(|p| pictures.get(&p)) {
                        commands
                            .entity(node)
                            .insert(ImageNode::new(image).with_mode(NodeImageMode::Stretch));
                    }
                    across = icon_at.right;
                }
                if let Some((name, part)) = name_part {
                    let name_at = part.bounds.place(name.bounds(slot_at));
                    let laid = Laid {
                        width: Some(name_at.width()),
                        margin: Vec2::new(name_at.left - across, 0.0),
                        ..default()
                    };
                    label(commands, row, laid, part, objective.text.clone());
                }
            }
        }
    }

    let Debriefed { playing, next, .. } = debriefed;
    let buttons: [(&str, &str, Option<Does>); 5] = [
        (SAVE_FILM, "debriefing.save_film", None),
        (SCORE, "debriefing.score", None),
        (
            REPLAY,
            "debriefing.replay",
            Some(Box::new(replay(playing.clone()))),
        ),
        (
            NEXT,
            "debriefing.next",
            Some(Box::new(next_mission(playing.clone()))),
        ),
        (
            EXIT,
            "debriefing.exit",
            Some(Box::new(|b: &mut EntityCommands| {
                b.observe(crate::menu::go(Screen::Campaign));
            })),
        ),
    ];
    for (name, id, on) in buttons {
        let state = shown(name, *next);
        let Some(widget) = named(name).filter(|_| state != Shown::Hidden) else {
            continue;
        };
        let mut spawned = button(
            commands,
            stage,
            widget,
            id,
            state,
            &strings,
            &mut pictures,
            (&mut letters, faces),
        );
        if let (Some(on), Shown::Enabled) = (on, state) {
            on(&mut spawned);
        }
    }
}

/// What a button is given to do when pressed.
type Does = Box<dyn FnOnce(&mut EntityCommands)>;

/// Has a button play the next mission.
fn next_mission(playing: Playing) -> impl FnOnce(&mut EntityCommands) {
    move |button| {
        let Playing { campaign, mission } = playing;
        button.observe(move |_: On<Activate>, mut commands: Commands| {
            commands.queue(move |world: &mut World| {
                crate::campaigns::play(world, campaign, mission + 1, false)
            });
        });
    }
}

/// Has a button play the mission again.
fn replay(playing: Playing) -> impl FnOnce(&mut EntityCommands) {
    move |button| {
        let Playing { campaign, mission } = playing;
        button.observe(move |_: On<Activate>, mut commands: Commands| {
            commands.queue(move |world: &mut World| {
                crate::campaigns::play(world, campaign, mission, true)
            });
        });
    }
}

/// A panel's view: its tiled frame and fill.
fn panel(commands: &mut Commands, stage: Entity, widget: &Widget, pictures: &mut Pictures) {
    let at = widget.bounds(Rect::SCREEN);
    let Some(view) = &widget.view else {
        return;
    };
    for child in &view.children {
        if let Some(tiles) = &child.tiles {
            tiled(commands, stage, child.bounds.place(at), tiles, pictures);
        }
    }
}

/// Draws a tiled decal over `at` as one picture, composed at the
/// layouts' size, so its pieces can't come apart where the window's
/// pixels don't fall on theirs.
fn tiled(
    commands: &mut Commands,
    parent: Entity,
    at: Rect,
    tiles: &Tiles,
    pictures: &mut Pictures,
) {
    let size = UVec2::new(at.width().round() as u32, at.height().round() as u32);
    let Some(image) = compose(size, tiles, pictures) else {
        return;
    };
    commands.spawn((
        Laid::over(at, Vec2::ZERO),
        Node::default(),
        ImageNode::new(pictures.images.add(image)).with_mode(NodeImageMode::Stretch),
        Pickable::IGNORE,
        ChildOf(parent),
    ));
}

/// A picture's size and pixels, four bytes each.
struct Pixels {
    size: UVec2,
    data: Vec<u8>,
}

impl Pixels {
    /// The pixel at `x`, `y`, the picture repeated past its edges.
    fn at(&self, x: u32, y: u32) -> &[u8] {
        let (x, y) = (x % self.size.x.max(1), y % self.size.y.max(1));
        let i = ((y * self.size.x + x) * 4) as usize;
        self.data.get(i..i + 4).unwrap_or(&[0; 4])
    }
}

/// A tiled decal `size` across and down: the corners' quarters in the
/// corners, each edge's picture repeated along it from its start, and the
/// centre's repeated over the rest from its top left.
fn compose(size: UVec2, tiles: &Tiles, pictures: &mut Pictures) -> Option<Image> {
    let mut read = |path: &str| -> Option<Pixels> {
        let (handle, _) = pictures.get(path)?;
        let image = crate::ui::rgba8(pictures.images.get(&handle)?)?;
        Some(Pixels {
            size: image.size(),
            data: image.data?,
        })
    };
    let corners = read(&tiles.corners)?;
    let [left, right, top, bottom, centre] = [
        &tiles.left,
        &tiles.right,
        &tiles.top,
        &tiles.bottom,
        &tiles.center,
    ]
    .map(|p| read(p));
    let (left, right, top, bottom, centre) = (left?, right?, top?, bottom?, centre?);
    let c = corners.size / 2;
    let (w, h) = (size.x, size.y);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let column = (x >= c.x) as u8 + (x >= w.saturating_sub(c.x)) as u8;
            let row = (y >= c.y) as u8 + (y >= h.saturating_sub(c.y)) as u8;
            // Within the corners' right or bottom quarters.
            let (rx, ry) = (
                (x + c.x * 2).saturating_sub(w),
                (y + c.y * 2).saturating_sub(h),
            );
            let pixel = match (column, row) {
                (0, 0) => corners.at(x, y),
                (2, 0) => corners.at(rx, y),
                (0, 2) => corners.at(x, ry),
                (2, 2) => corners.at(rx, ry),
                (1, 0) => top.at(x - c.x, y),
                (1, 2) => bottom.at(x - c.x, (y + bottom.size.y).saturating_sub(h)),
                (0, 1) => left.at(x, y - c.y),
                (2, 1) => right.at((x + right.size.x).saturating_sub(w), y - c.y),
                _ => centre.at(x - c.x, y - c.y),
            };
            data.extend_from_slice(pixel);
        }
    }
    Some(Image::new(
        bevy::render::render_resource::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    ))
}

/// The bounds of a panel's viewport, the panel being at `at`.
fn viewport(panel: &Widget, at: Rect) -> Rect {
    let viewport = panel
        .children
        .iter()
        .find(|c| c.find(ITEMS).is_some() || c.child(ITEMS).is_some());
    viewport.map_or(at, |v| v.bounds(at))
}

/// A panel's scrolling box, over its viewport's item panel, and its
/// scroll bar, hidden until what's in the box is taller than it. Gives the
/// column its items go in.
fn scrolling(
    commands: &mut Commands,
    stage: Entity,
    panel: &Widget,
    at: Rect,
    pictures: &mut Pictures,
) -> Entity {
    let viewport_widget = panel.children.iter().find(|c| c.child(ITEMS).is_some());
    let viewport_at = viewport(panel, at);
    let items_at = viewport_widget
        .and_then(|v| v.child(ITEMS))
        .map_or(viewport_at, |i| i.bounds(viewport_at));
    let bar = viewport_widget.and_then(|v| v.child(SCROLL_BAR));
    let bar_at = bar.map(|b| b.bounds(viewport_at));
    let bar_node = commands
        .spawn((
            Laid::over(bar_at.unwrap_or(items_at), Vec2::ZERO),
            Node::default(),
            Visibility::Hidden,
            ChildOf(stage),
        ))
        .id();
    let area = commands
        .spawn((
            Laid::over(items_at, Vec2::ZERO),
            Node {
                flex_direction: FlexDirection::Column,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
            ScrollArea,
            RelativeCursorPosition::default(),
            ChildOf(stage),
        ))
        .id();
    let content = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(area),
        ))
        .id();
    let mut grip = Entity::PLACEHOLDER;
    let mut travel = [0.0, 0.0];
    if let (Some(bar), Some(bar_at)) = (bar, bar_at) {
        for child in &bar.children {
            let child_at = child.bounds(bar_at);
            let rel = |r: Rect| Rect {
                left: r.left - bar_at.left,
                top: r.top - bar_at.top,
                right: r.right - bar_at.left,
                bottom: r.bottom - bar_at.top,
            };
            match child.kind.as_deref() {
                Some("SLIDER") => {
                    let background = child.parts.iter().find_map(|p| p.texture.as_deref());
                    if let Some((image, _)) = background.and_then(|p| pictures.get(p)) {
                        commands.spawn((
                            Laid::over(rel(child_at), Vec2::ZERO),
                            Node::default(),
                            ImageNode::new(image).with_mode(NodeImageMode::Tiled {
                                tile_x: false,
                                tile_y: true,
                                stretch_value: 1.0,
                            }),
                            Tiling,
                            Pickable::IGNORE,
                            ChildOf(bar_node),
                        ));
                    }
                    let picture = child
                        .find("Grip")
                        .and_then(|g| g.view.as_ref())
                        .and_then(|v| {
                            v.children
                                .iter()
                                .find(|c| c.shown(&tgdata::widgets::RESTING))
                        });
                    if let Some((image, size)) = picture
                        .and_then(|p| p.texture.as_deref())
                        .and_then(|p| pictures.get(p))
                    {
                        let slider = rel(child_at);
                        let height = size.y as f32;
                        travel = [slider.top, slider.bottom - height];
                        grip = commands
                            .spawn((
                                Laid {
                                    at: Some(Vec2::new(slider.left, slider.top)),
                                    width: Some(slider.width()),
                                    height: Some(height),
                                    ..default()
                                },
                                Node::default(),
                                ImageNode::new(image).with_mode(NodeImageMode::Stretch),
                                Pickable::IGNORE,
                                ChildOf(bar_node),
                            ))
                            .id();
                    }
                }
                Some("PUSH_BUTTON") => {
                    let by = if child.name == "LessButton" {
                        -ROW
                    } else {
                        ROW
                    };
                    let faces: Vec<_> = (child.view.iter().flat_map(|v| &v.children))
                        .filter_map(|f| Some((f.clone(), pictures.get(f.texture.as_deref()?)?.0)))
                        .collect();
                    let arrow = commands
                        .spawn((
                            Laid::over(rel(child_at), Vec2::ZERO),
                            Node::default(),
                            Arrow { area, by },
                            Button,
                            crate::ui::Click::PUSH,
                            Hovered::default(),
                            ChildOf(bar_node),
                        ))
                        .observe(scroll_by)
                        .id();
                    for (element, image) in faces {
                        commands.spawn((
                            fill(),
                            ImageNode::new(image).with_mode(NodeImageMode::Stretch),
                            Look(vec![element]),
                            Pickable::IGNORE,
                            ChildOf(arrow),
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    commands.entity(area).insert(Scrolled {
        bar: bar_node,
        grip,
        travel,
    });
    content
}

/// A node filling its parent.
fn fill() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        ..default()
    }
}

/// Scrolls an arrow's box by a row.
fn scroll_by(
    activate: On<Activate>,
    arrows: Query<&Arrow>,
    scale: Res<LayoutScale>,
    mut areas: Query<(&mut ScrollPosition, &ComputedNode)>,
) {
    let Ok(arrow) = arrows.get(activate.entity) else {
        return;
    };
    if let Ok((mut at, node)) = areas.get_mut(arrow.area) {
        // Layout keeps what's drawn within the content but not the position
        // asked for, which would otherwise run on past the end.
        let end = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        at.y = (at.y + arrow.by * scale.0).clamp(0.0, end);
    }
}

/// One of the buttons, drawn from its layout in the states it's held in.
#[allow(clippy::too_many_arguments)]
fn button<'a>(
    commands: &'a mut Commands,
    stage: Entity,
    widget: &Widget,
    id: &str,
    state: Shown,
    strings: &tgdata::Strings,
    pictures: &mut Pictures,
    (letters, faces): (&mut Letters, &mut Assets<Face>),
) -> EntityCommands<'a> {
    let at = widget.bounds(Rect::SCREEN);
    let pictured: Vec<_> = (widget.view.iter().flat_map(|v| &v.children))
        .filter_map(|f| Some((f.clone(), pictures.get(f.texture.as_deref()?)?.0)))
        .collect();
    let client = widget.child("Client");
    let words = client.and_then(|c| {
        let part = c.view.as_ref().filter(|v| v.text.is_some())?;
        Some((c.bounds(at), part.clone()))
    });
    let id = commands
        .spawn((
            Laid::over(at, Vec2::ZERO),
            Node::default(),
            Button,
            crate::ui::Click::PUSH,
            Hovered::default(),
            crate::ui::called(id),
            RelativeCursorPosition::default(),
            ChildOf(stage),
        ))
        .id();
    if state == Shown::Disabled {
        commands.entity(id).insert(InteractionDisabled);
    }
    for (element, image) in pictured {
        commands.spawn((
            fill(),
            ImageNode::new(image).with_mode(NodeImageMode::Stretch),
            Look(vec![element]),
            Visibility::Hidden,
            Pickable::IGNORE,
            ChildOf(id),
        ));
    }
    if let Some((client_at, part)) = words {
        let font = part.font.as_deref().unwrap_or(PLAIN);
        letters.read(pictures.game, faces, font);
        let colour = Color::srgb_from_array(part.colour);
        let disabled = (part.children.iter())
            .find(|o| o.when.iter().any(|w| w == "DISABLED"))
            .map_or(colour, |o| Color::srgb_from_array(o.colour));
        let text = strings.localized(part.text.as_deref().unwrap_or_default());
        let holder = commands
            .spawn((
                Laid::over(client_at, Vec2::new(at.left, at.top)),
                Node {
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(id),
            ))
            .id();
        commands.spawn((
            letters.text(font, &text, colour),
            TextLayout::new(Justify::Center, LineBreak::NoWrap),
            Words { colour, disabled },
            ChildOf(holder),
        ));
    }
    commands.entity(id)
}

/// Fits the [`Stage`] to the largest rectangle of the layouts' shape
/// centred in what's drawn to, black beside it, setting the [`LayoutScale`]
/// to match. Set here rather than as the screen opens, as the match's
/// interface takes its own down as the match is left.
pub(super) fn fit(
    mut commands: Commands,
    cameras: Query<&Camera, With<Drawer>>,
    ui: Res<UiScale>,
    layout: Option<ResMut<LayoutScale>>,
    mut stages: Query<&mut Node, With<Stage>>,
) {
    let Some((size, scale)) = cameras
        .iter()
        .find_map(|c| Some((c.physical_target_size()?, c.target_scaling_factor()?)))
    else {
        return;
    };
    let (at, size) = crate::hud::original::fit(size);
    let fitted = LayoutScale::of(size.y as f32 / scale / ui.0, size.y as f32);
    match layout {
        Some(mut layout) => _ = layout.set_if_neq(fitted),
        None => commands.insert_resource(fitted),
    }
    for mut node in &mut stages {
        let mut placed = node.clone();
        crate::ui_scale::place_on_map(
            &mut placed,
            at.as_vec2() / scale,
            size.as_vec2() / scale,
            &ui,
        );
        node.set_if_neq(placed);
    }
}

/// Keeps [`Laid`] nodes and [`Tiling`] pictures to the [`LayoutScale`].
pub(super) fn lay(
    scale: Res<LayoutScale>,
    mut nodes: Query<(&Laid, &mut Node)>,
    mut tiled: Query<&mut ImageNode, With<Tiling>>,
) {
    let s = scale.0;
    for (laid, mut node) in &mut nodes {
        let mut placed = node.clone();
        if let Some(at) = laid.at {
            placed.position_type = PositionType::Absolute;
            placed.left = px(at.x * s);
            placed.top = px(at.y * s);
        }
        if let Some(width) = laid.width {
            placed.width = px(width * s);
        }
        if let Some(height) = laid.height {
            placed.height = px(height * s);
        }
        if let Some(height) = laid.min_height {
            placed.min_height = px(height * s);
        }
        placed.margin.left = px(laid.margin.x * s);
        placed.margin.top = px(laid.margin.y * s);
        node.set_if_neq(placed);
    }
    for mut image in &mut tiled {
        if let NodeImageMode::Tiled {
            tile_x,
            tile_y,
            stretch_value,
        } = image.image_mode
            && stretch_value != scale.1
        {
            image.image_mode = NodeImageMode::Tiled {
                tile_x,
                tile_y,
                stretch_value: scale.1,
            };
        }
    }
}

/// Draws each button, and each scroll bar's arrows, in the states it's in.
pub(super) fn show_buttons(
    buttons: Query<(
        &Hovered,
        Has<bevy::ui::Pressed>,
        Has<InteractionDisabled>,
        &Children,
    )>,
    mut faces: Query<(&Look, &mut Visibility)>,
    mut words: Query<(&Words, &mut TextColor)>,
    holders: Query<&Children>,
) {
    for (hovered, pressed, disabled, children) in &buttons {
        let usable = !disabled;
        let holding = [
            if usable { "ENABLED" } else { "DISABLED" },
            if hovered.get() && usable {
                "FOCUSED"
            } else {
                "UNFOCUSED"
            },
            if pressed && usable {
                "PRESSED"
            } else {
                "UNPRESSED"
            },
            "UNSELECTED",
            "UNTARGETED",
            "CLOSED",
        ];
        for &child in children {
            if let Ok((face, mut shown)) = faces.get_mut(child) {
                let all = face.0.iter().all(|e| e.shown(&holding));
                shown.set_if_neq(crate::ui::visible(all));
            }
            for &text in holders.get(child).into_iter().flatten() {
                if let Ok((look, mut colour)) = words.get_mut(text) {
                    let wanted = if usable { look.colour } else { look.disabled };
                    colour.set_if_neq(TextColor(wanted));
                }
            }
        }
    }
}

/// Shows each box's scroll bar while what's in it is taller than the box,
/// its grip as far down the bar as the box is scrolled.
pub(super) fn show_bars(
    scale: Res<LayoutScale>,
    areas: Query<(&Scrolled, &ComputedNode, &ScrollPosition)>,
    mut visibility: Query<&mut Visibility>,
    mut laid: Query<&mut Laid>,
) {
    for (scrolled, node, at) in &areas {
        let inverse = node.inverse_scale_factor();
        let shown_height = node.size().y * inverse;
        let content = node.content_size().y * inverse;
        let over = content - shown_height;
        if let Ok(mut bar) = visibility.get_mut(scrolled.bar) {
            bar.set_if_neq(crate::ui::visible(over > 0.5));
        }
        if let Ok(mut grip) = laid.get_mut(scrolled.grip) {
            let share = if over > 0.0 {
                (at.y / over).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let [top, bottom] = scrolled.travel;
            let y = top + (bottom - top) * share;
            let current = grip.at.map(|a| a.y);
            if current != Some(y) && scale.0 > 0.0 {
                let x = grip.at.map_or(0.0, |a| a.x);
                grip.at = Some(Vec2::new(x, y));
            }
        }
    }
}

/// Takes down the [`LayoutScale`] [`fit`] set.
pub(super) fn leave(mut commands: Commands) {
    commands.remove_resource::<LayoutScale>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_mission_shows_only_when_offered_and_the_rest_keep_their_places() {
        assert_eq!(shown(NEXT, true), Shown::Enabled);
        assert_eq!(shown(NEXT, false), Shown::Hidden);
        for button in [REPLAY, EXIT] {
            assert_eq!(shown(button, false), Shown::Enabled);
        }
        assert_eq!(shown(SCORE, true), Shown::Disabled);
        assert_eq!(shown(SAVE_FILM, true), Shown::Hidden);
    }

    #[test]
    fn the_backdrop_follows_the_outcome() {
        assert_eq!(backdrop_key("top_left", true), "decal_top_left_won");
        assert_eq!(
            backdrop_key("bottom_right", false),
            "decal_bottom_right_lost"
        );
    }

    #[test]
    fn an_objective_still_active_shows_as_failed() {
        assert_eq!(icon_key(Standing::Completed), "icon_completed");
        assert_eq!(icon_key(Standing::Failed), "icon_failed");
        assert_eq!(icon_key(Standing::Active), "icon_failed");
    }
}
