//! A campaign mission's debriefing as the original interface draws it,
//! from its layout, fitted to the window at the layouts' 4:3 shape.
//! `docs/spec/campaigns.toml` says what it shows, under "Debriefing".

use bevy::image::CompressedImageFormats;
use bevy::prelude::*;
use bevy::text::Font as Face;
use bevy::ui_widgets::Activate;
use tgdata::widgets::Rect;
use tgsim::Standing;

use super::{Debrief, Debriefed};
use crate::Screen;
use crate::campaigns::Playing;
use crate::hud::original::Pictures;
use crate::hud::original::laid::{self, Kit, Laid, ROW, Stage};
use crate::hud::original::lettering::{LayoutScale, Letters};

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
const SLOT: &str = "Slot";
const SLOT_NAME: &str = "NameLabel";
const SLOT_ICON: &str = "StatusIcon";

/// The buttons, by what each does.
const SAVE_FILM: &str = "SaveFilmButton";
const SCORE: &str = "ScoringButton";
const REPLAY: &str = "ReplayButton";
const NEXT: &str = "PlayNextButton";
const EXIT: &str = "ExitButton";

/// The camera the screen is drawn by.
#[derive(Component)]
pub(super) struct Drawer;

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
    let mut pictures = Pictures::new(game, None, images, formats);
    let mut letters = Letters::default();
    let mut kit = Kit {
        pictures: &mut pictures,
        letters: &mut letters,
        faces,
        strings: &strings,
    };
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
        if let Some((image, _)) = path.and_then(|p| kit.pictures.sized(&p)) {
            commands.spawn((
                Laid::over(widget.bounds(Rect::SCREEN), origin),
                Node::default(),
                ImageNode::new(image).with_mode(NodeImageMode::Stretch),
                Pickable::IGNORE,
                ChildOf(stage),
            ));
        }
    }

    // In the layout's order, each over those before, then the buttons.
    for widget in widgets.iter() {
        let name = widget.name.as_str();
        let at = widget.bounds(Rect::SCREEN);
        if name == TITLE {
            if let Some(part) = widget.label_part() {
                let words = debriefed.name.clone();
                let laid = Laid::over(part.bounds.place(at), origin);
                laid::label(commands, stage, laid, part, words, &mut kit);
            }
        } else if name == STATUS {
            laid::panel(commands, stage, widget, kit.pictures);
            let Some(items) = widget.find(ITEMS) else {
                continue;
            };
            let content = laid::scrolling(commands, stage, widget, at, kit.pictures);
            let Some(status) = items.find(STATUS_LABEL) else {
                continue;
            };
            let Some(part) = status.label_part() else {
                continue;
            };
            let within = items.bounds(laid::viewport(widget, at).1);
            let width = part.bounds.place(status.bounds(within)).width();
            let laid = Laid {
                width: Some(width),
                ..default()
            };
            laid::label(
                commands,
                content,
                laid,
                part,
                debriefed.said.clone(),
                &mut kit,
            );
        } else if OBJECTIVES.iter().any(|(heading, ..)| *heading == name) {
            if let Some(part) = widget.label_part() {
                let words = strings.localized(part.text.as_deref().unwrap_or_default());
                let laid = Laid::over(part.bounds.place(at), origin);
                laid::label(commands, stage, laid, part, words, &mut kit);
            }
        } else if let Some((_, _, primary)) = OBJECTIVES.iter().find(|(_, p, _)| *p == name) {
            laid::panel(commands, stage, widget, kit.pictures);
            let content = laid::scrolling(commands, stage, widget, at, kit.pictures);
            let Some(slot) = widget.child(SLOT) else {
                continue;
            };
            let name_part = slot
                .child(SLOT_NAME)
                .and_then(|n| Some((n, n.label_part()?)));
            let font = name_part.map(|(_, part)| kit.font(part));
            let icon = slot.child(SLOT_ICON);
            let slot_at = Rect {
                left: 0.0,
                top: 0.0,
                right: at.width(),
                bottom: ROW,
            };
            for objective in super::debriefed(&debrief.objectives, *primary) {
                let icon = icon.map(|icon| {
                    let path = widget.fields.image(icon_key(objective.standing));
                    let image = path.and_then(|p| kit.pictures.sized(&p)).map(|(i, _)| i);
                    (icon.bounds(slot_at), image)
                });
                let words = name_part.zip(font.as_deref()).map(|((name, part), font)| {
                    let at = part.bounds.place(name.bounds(slot_at));
                    // The rows' text starts at their tops.
                    let at = Rect { top: 0.0, ..at };
                    let colour = Color::srgb_from_array(part.colour);
                    (at, font, objective.text.clone(), colour)
                });
                laid::line(commands, content, 0.0, icon, words, kit.letters);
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
        let disabled = state == Shown::Disabled;
        let mut spawned = laid::button(
            commands,
            stage,
            (widget, Rect::SCREEN),
            id,
            disabled,
            &mut kit,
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
