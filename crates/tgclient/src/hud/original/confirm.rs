//! Questions and notices asked over the match as the original draws them,
//! from its layout's `GameMessageBox`: the tiled box sized to the question
//! and centred on the screen, the question's lines, and a row of the
//! layout's buttons. What's asked, and what each answer does, is the
//! [`Question`](crate::confirm::Question) both interfaces share;
//! the box is laid out as [message-boxes](../../../../docs/spec/message-boxes.toml#size) has it.

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::text::Font as Face;
use bevy::ui_widgets::Activate;
use tgdata::widgets::{Rect, SCREEN, ViewElement, Widget};

use super::DRAWN;
use super::laid::{self, Kit, Laid, Stage};
use super::lettering::Letters;
use crate::confirm::{Answer, Asking};
use crate::ui::{ButtonId, Surface};
use crate::{Loaded, Local, Sim};

const WIDGET: &str = "GameMessageBox";
const LABEL: &str = "MessageBoxLabel";
const BUTTON: &str = "MessageBoxButton";
const BUTTON_LABEL: &str = "MessageBoxButtonLabel";

/// The box's sizes, read from its layout, in layout units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sizes {
    pub border: f32,
    pub spacing: f32,
    pub min: Vec2,
    pub max: Vec2,
    pub button: Vec2,
}

/// The stock sizes, for a layout that lacks them
/// ([message-boxes](../../../../docs/spec/message-boxes.toml#values)).
const STOCK: Sizes = Sizes {
    border: 48.0,
    spacing: 50.0,
    min: Vec2::new(518.0, 203.0),
    max: Vec2::new(800.0, 600.0),
    button: Vec2::new(182.0, 46.0),
};

/// Where a box's parts go, within the box, and how big it is.
#[derive(Debug, PartialEq)]
pub(super) struct Placed {
    pub size: Vec2,
    pub text: Rect,
    pub buttons: Vec<f32>,
    pub button_top: f32,
}

/// Lays out a box whose text is `text` across and down, with `buttons`
/// buttons ([message-boxes](../../../../docs/spec/message-boxes.toml#size)).
pub(super) fn place(sizes: Sizes, text: Vec2, buttons: usize) -> Placed {
    let Sizes {
        border,
        spacing,
        min,
        max,
        button,
    } = sizes;
    let row = match buttons {
        0 => 0.0,
        _ => button.y + spacing,
    };
    let width = text.x.min(max.x - 2.0 * border);
    let height = text.y.min(max.y - 2.0 * border - row).max(0.0);
    // Two or three spread from the left border to the text's right edge,
    // a button and a spacing apart at least.
    let step = match buttons {
        0 | 1 => 0.0,
        n => ((width - button.x) / (n - 1) as f32).max(button.x + spacing),
    };
    let row_width = match buttons {
        0 => 0.0,
        n => step * (n - 1) as f32 + button.x,
    };
    let content = width.max(row_width);
    let size = Vec2::new(content + 2.0 * border, border + height + row + border).clamp(min, max);
    let buttons = match buttons {
        0 => vec![],
        1 => vec![(size.x - button.x) / 2.0],
        n => (0..n).map(|i| border + step * i as f32).collect(),
    };
    Placed {
        size,
        text: Rect {
            left: border,
            top: border,
            right: size.x - border,
            bottom: border + height,
        },
        buttons,
        button_top: border + height + spacing,
    }
}

/// `words` broken into lines no wider than `width`, as `measure` measures
/// them, at their own line breaks and then between words.
pub(super) fn lines(words: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for given in words.split('\n') {
        let mut line = String::new();
        for word in given.split(' ') {
            let longer = match line.is_empty() {
                true => word.to_string(),
                false => format!("{line} {word}"),
            };
            if !line.is_empty() && measure(&longer) > width {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
    }
    lines
}

/// What the box is drawn from, read from its layout as the interface goes
/// up.
#[derive(Resource)]
pub(super) struct Look {
    sizes: Sizes,
    frame: Option<ViewElement>,
    label: Option<ViewElement>,
    button: Option<Widget>,
}

/// A question drawn in the original's look.
#[derive(Component)]
pub(super) struct Restyled;

pub(super) fn read(mut commands: Commands, loaded: Res<Loaded>) {
    let widgets = loaded.game.game_widgets();
    // Without the box in its layout, questions keep our look.
    let Some(widget) = widgets.iter().find(|w| w.name == WIDGET) else {
        return;
    };
    let pair = |key: &str, or: Vec2| {
        let value = widget.fields.value(key);
        let mut parts = value.into_iter().flat_map(|v| v.split(','));
        let mut next = || parts.next().and_then(|p| p.trim().parse().ok());
        match (next(), next()) {
            (Some(x), Some(y)) => Vec2::new(x, y),
            _ => or,
        }
    };
    let number = |key: &str, or: f32| widget.fields.number(key).unwrap_or(or);
    let button = widget.child(BUTTON).cloned();
    let button_size = (button.as_ref())
        .map(|b| b.bounds(Rect::SCREEN))
        .map_or(STOCK.button, |at| Vec2::new(at.width(), at.height()));
    commands.insert_resource(Look {
        sizes: Sizes {
            border: number("border_size", STOCK.border),
            spacing: number("widget_spacing", STOCK.spacing),
            min: pair("minimum_size", STOCK.min),
            max: pair("maximum_size", STOCK.max),
            button: button_size,
        },
        frame: widget.view.clone(),
        label: widget.child(LABEL).and_then(|l| l.label_part().cloned()),
        button,
    });
}

/// Draws each question that's up in the original's look in place of ours,
/// its buttons answering as ours would.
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
    asked: Query<(Entity, &Asking), Without<Restyled>>,
    rows: Query<&Children>,
    answers: Query<&Answer>,
) {
    if asked.is_empty() {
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
    for (root, asking) in &asked {
        // What has more in it than words and answers, such as a field to
        // type in, keeps our look, which draws it.
        if rows.get(asking.body).is_ok_and(|b| !b.is_empty()) {
            commands.entity(root).insert(Restyled);
            continue;
        }
        let offered: Vec<(Entity, &Answer)> = (rows.get(asking.row).into_iter().flatten())
            .filter_map(|&a| Some((a, answers.get(a).ok()?)))
            .collect();
        draw(&mut commands, root, asking, &offered, &look, &mut kit);
        // Ours stays, hidden, to answer as it would; its ids are the
        // drawn buttons' now.
        if let Ok(mut panel) = commands.get_entity(asking.panel) {
            panel
                .entry::<Node>()
                .and_modify(|mut n| n.display = Display::None);
        }
        for (answer, _) in &offered {
            commands.entity(*answer).remove::<ButtonId>();
        }
        // Nothing's drawn behind the box.
        commands.entity(root).insert((Restyled, Surface::Clear));
    }
}

/// Draws `asking` over `root` in the original's look, `offered` its
/// answers in order.
fn draw(
    commands: &mut Commands,
    root: Entity,
    asking: &Asking,
    offered: &[(Entity, &Answer)],
    look: &Look,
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
            ChildOf(root),
        ))
        .id();
    let (font, line) = match &look.label {
        Some(label) => {
            let font = kit.font(label);
            let line = kit.letters.measure(&font, "").1;
            (Some(font), line)
        }
        None => (None, 0.0),
    };
    let broken = match &font {
        Some(font) => lines(&asking.words, look.sizes.max.x, |l| {
            kit.letters.measure(font, l).0
        }),
        None => vec![],
    };
    let widest = (broken.iter())
        .filter_map(|l| Some(kit.letters.measure(font.as_deref()?, l).0))
        .fold(0.0, f32::max);
    let text = Vec2::new(widest, line * broken.len() as f32);
    let placed = place(look.sizes, text, offered.len());
    let corner = (Vec2::from(SCREEN) - placed.size) / 2.0;
    let at = Rect {
        left: corner.x,
        top: corner.y,
        right: corner.x + placed.size.x,
        bottom: corner.y + placed.size.y,
    };
    let within = |r: Rect| Rect {
        left: at.left + r.left,
        top: at.top + r.top,
        right: at.left + r.right,
        bottom: at.top + r.bottom,
    };
    if let Some(frame) = &look.frame {
        laid::elements(commands, stage, frame, at, kit);
    }
    if let Some(label) = &look.label {
        // Drawn broken to fit its area, which may take more lines than
        // the box was sized for ([message-boxes](../../../../docs/spec/message-boxes.toml#text-drawn-lines)).
        let area = placed.text.right - placed.text.left;
        let words = match &font {
            Some(font) => lines(&asking.words, area, |l| kit.letters.measure(font, l).0),
            None => vec![],
        };
        let words = words.join("\n");
        let text_at = Laid::over(within(placed.text), Vec2::ZERO);
        laid::label(commands, stage, text_at, label, words, kit);
    }
    let Some(button) = &look.button else {
        return;
    };
    let words = (button.child(BUTTON_LABEL)).and_then(|l| Some((l, l.label_part()?)));
    let size = look.sizes.button;
    for (&left, (answer, said)) in placed.buttons.iter().zip(offered) {
        let button_at = within(Rect {
            left,
            top: placed.button_top,
            right: left + size.x,
            bottom: placed.button_top + size.y,
        });
        let answer = *answer;
        let id = laid::button(commands, stage, (button, button_at), &said.id, false, kit)
            .observe(move |_: On<Activate>, mut commands: Commands| {
                commands.trigger(Activate { entity: answer });
            })
            .id();
        if let Some((label, part)) = words {
            let label_at = label.bounds(button_at);
            let label_at = part.bounds.place(label_at);
            let origin = Vec2::new(button_at.left, button_at.top);
            let holder = laid::label(
                commands,
                id,
                Laid::over(label_at, origin),
                part,
                said.words.clone(),
                kit,
            );
            commands.entity(holder).insert(Pickable::IGNORE);
        }
    }
}

/// Gives each question ours to draw again as the original's interface
/// comes down, its drawn box going with it.
pub(super) fn leave(
    mut commands: Commands,
    asked: Query<(Entity, &Asking), With<Restyled>>,
    rows: Query<&Children>,
    answers: Query<&Answer>,
    mut nodes: Query<&mut Node>,
) {
    for (root, asking) in &asked {
        if let Ok(mut panel) = nodes.get_mut(asking.panel) {
            panel.display = Display::Flex;
        }
        for &answer in rows.get(asking.row).into_iter().flatten() {
            if let Ok(said) = answers.get(answer) {
                commands
                    .entity(answer)
                    .insert(crate::ui::called(said.id.clone()));
            }
        }
        (commands.entity(root))
            .remove::<Restyled>()
            .insert(Surface::Scrim);
    }
    commands.remove_resource::<Look>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(text: [f32; 2], buttons: usize) -> Placed {
        place(STOCK, Vec2::from(text), buttons)
    }

    #[test]
    fn a_short_confirmation_is_held_at_the_least_size() {
        let p = placed([100.0, 15.0], 2);
        assert_eq!(p.size, Vec2::new(518.0, 207.0));
        assert_eq!(p.buttons, [48.0, 280.0]);
        assert_eq!(p.button_top, 113.0);
        assert_eq!((Vec2::from(SCREEN) - p.size) / 2.0, Vec2::new(253.0, 280.5));
    }

    #[test]
    fn wide_text_spreads_the_buttons_to_its_edges() {
        let p = placed([600.0, 30.0], 2);
        assert_eq!(p.size, Vec2::new(696.0, 222.0));
        assert_eq!(p.buttons, [48.0, 466.0]);
        assert_eq!(p.button_top, 128.0);
    }

    #[test]
    fn a_single_button_is_centred_on_the_box() {
        let p = placed([300.0, 30.0], 1);
        assert_eq!(p.size, Vec2::new(518.0, 222.0));
        assert_eq!(p.buttons, [168.0]);
        assert_eq!(p.button_top, 128.0);
    }

    #[test]
    fn text_is_held_within_the_most_the_box_allows() {
        let p = placed([900.0, 900.0], 2);
        assert_eq!(p.size, Vec2::new(800.0, 600.0));
        assert_eq!(p.text.right - p.text.left, 704.0);
        assert_eq!(p.text.bottom - p.text.top, 600.0 - 96.0 - 96.0);
    }

    #[test]
    fn leaving_gives_the_question_back_to_our_look() {
        let mut app = App::new();
        app.add_systems(Update, leave);
        let world = app.world_mut();
        let panel = world
            .spawn(Node {
                display: Display::None,
                ..default()
            })
            .id();
        let row = world.spawn_empty().id();
        let said = Answer {
            words: "Ok".into(),
            id: "confirm.ok".into(),
        };
        let answer = world.spawn((said, ChildOf(row))).id();
        let words = "Sure?".to_string();
        let body = world.spawn_empty().id();
        let asking = Asking {
            words,
            panel,
            body,
            row,
        };
        let root = world.spawn((asking, Restyled, Surface::Clear)).id();
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Node>(panel).unwrap().display, Display::Flex);
        assert_eq!(world.get::<ButtonId>(answer).unwrap().0, "confirm.ok");
        assert!(world.get::<Restyled>(root).is_none());
        assert_eq!(world.get::<Surface>(root), Some(&Surface::Scrim));
    }

    #[test]
    fn lines_break_between_words_and_where_given() {
        let measure = |l: &str| l.len() as f32;
        let broken = lines("one two three\nfour", 8.0, measure);
        assert_eq!(broken, ["one two", "three", "four"]);
        // A word longer than the width keeps a line of its own.
        assert_eq!(lines("abcdefghij x", 8.0, measure), ["abcdefghij", "x"]);
    }
}
