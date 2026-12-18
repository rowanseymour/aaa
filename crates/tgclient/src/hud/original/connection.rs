//! The connection dialog as the original draws it, from its layout's
//! `ConnectionStatusDialog`: its frame and title, a slot for each client
//! in its list, the lower panel while the match is held, its chat, and
//! Close and Leave Game. What it shows is worked out, and kept filled in,
//! by [`connection`](crate::connection), which marks the parts it fills
//! in here as in its own look.

use bevy::image::TRANSPARENT_IMAGE_HANDLE;
use bevy::prelude::*;
use tgdata::widgets::{Rect, Widget};
use tgsim::Sides;

use super::laid::{self, Kit, Laid};
use super::lettering;
use super::messages::LogLetters;
use super::{Drawing, windows};
use crate::connection::{
    self as shared, Connected, Countdown, Kick, KickOf, KicksOf, PingGlyphOf, Shown, StandingOf,
    Typing, Votes,
};
use crate::drawn::{Drawn, Picture};
use crate::messages::{LINE_GAP, WholeLog};
use crate::ui;
use crate::{Loaded, Orders, Screen, Sim};

const WIDGET: &str = "ConnectionStatusDialog";
const TITLE: &str = "TitleLabel";
const SLOT: &str = "ClientSlotWidget";
const PLAYERS: &str = "PlayerPanel";
const LOWER: &str = "KickLaggingPlayersPanel";
const CHAT: &str = "ChatPanel";
const TOGGLE: &str = "KickToggle";
/// A line of the chat's log.
const LINE: &str = "MessageWidget";

/// The dialog's layout, while the original's interface is up, and the
/// pictures of the glyphs it draws: a side's mark, an observer's, and a
/// ping's, for its size.
#[derive(Resource)]
pub(crate) struct Look {
    widget: Widget,
    side: Option<String>,
    observer: Option<String>,
    ping: Option<String>,
}

/// Where the font's image of the glyph `name` is.
fn glyph(name: String) -> String {
    format!("{}/{name}.png", ui::GLYPH_DIR)
}

pub(super) fn read(mut commands: Commands, loaded: Res<Loaded>) {
    let widgets = loaded.game.game_widgets();
    // Without the dialog in its layout, it keeps our look.
    if let Some(widget) = widgets.iter().find(|w| w.name == WIDGET) {
        let game = &loaded.game;
        let ping = game.ping_look();
        commands.insert_resource(Look {
            widget: widget.clone(),
            side: game.side_glyph().map(glyph),
            observer: game.observer_glyph().map(glyph),
            ping: [ping.good, ping.middling, ping.bad]
                .into_iter()
                .flatten()
                .next()
                .map(glyph),
        });
    }
}

/// Forgets the dialog's layout as the original's interface comes down.
pub(super) fn leave(mut commands: Commands) {
    commands.remove_resource::<Look>();
}

/// Draws the dialog in the original's look where it's up and not drawn
/// yet.
pub(super) fn draw(
    mut commands: Commands,
    layout: Res<Look>,
    look: Res<shared::Look>,
    words: Res<shared::Words>,
    sim: Option<Res<Sim>>,
    mut drawing: Drawing,
    roots: Query<(Entity, &Shown), Without<Drawn>>,
) {
    if roots.is_empty() {
        return;
    }
    let sides = sim.as_ref().map(|sim| &sim.0.sides);
    drawing.draw(|kit| {
        for (root, shown) in &roots {
            let looks = (&*look, &*words);
            layout.draw::<Orders>(&mut commands, root, shown, looks, sides, kit);
            commands.entity(root).insert(Drawn);
        }
    });
}

impl Look {
    /// Draws the dialog as `shown` over `root`, with `look`'s icons,
    /// `words` and each client's side from `sides`.
    fn draw<C: Connected>(
        &self,
        commands: &mut Commands,
        root: Entity,
        shown: &Shown,
        (look, words): (&shared::Look, &shared::Words),
        sides: Option<&Sides>,
        kit: &mut Kit,
    ) {
        let widget = &self.widget;
        commands.entity(root).insert((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            GlobalZIndex(ui::layer::PAGE),
            ui::Covers,
            // Nothing's drawn behind it.
            ui::Surface::Clear,
        ));
        let stage = windows::stage(commands, root);
        commands
            .entity(stage)
            .insert((Picture, DespawnOnExit(Screen::Match)));
        let at = widget.bounds(Rect::SCREEN);
        if let Some(view) = &widget.view {
            laid::elements(commands, stage, view, Rect::SCREEN, kit);
        }
        if let Some(title) = widget.child(TITLE) {
            label(commands, stage, title, at, shown.title.clone(), kit);
        }
        if let (Some(players), Some(slot)) = (widget.child(PLAYERS), widget.child(SLOT)) {
            slots::<C>(
                commands,
                stage,
                (players, at),
                (slot, self),
                shown,
                (look, words),
                sides,
                kit,
            );
        }
        if shown.held
            && let Some(lower) = widget.child(LOWER)
        {
            lower_panel::<C>(commands, stage, (lower, at), kit);
        }
        if let Some(chat) = widget.child(CHAT) {
            chat_panel::<C>(commands, stage, (chat, at), kit);
        }
        let ends = [
            ("CloseDialogButton", "connection.close", shown.close),
            ("LeaveGameButton", "connection.leave", shown.leave),
        ];
        for (name, id, showing) in ends {
            let Some(button) = widget.child(name).filter(|_| showing) else {
                continue;
            };
            let mut button = laid::button(commands, stage, (button, at), id, false, kit);
            match name {
                "CloseDialogButton" => button.observe(shared::close),
                _ => button.observe(shared::ask_leave::<C>),
            };
        }
    }
}

/// The client slots, one under another in the player panel's list.
#[allow(clippy::too_many_arguments)]
fn slots<C: Connected>(
    commands: &mut Commands,
    stage: Entity,
    (players, within): (&Widget, Rect),
    (slot, glyphs): (&Widget, &Look),
    shown: &Shown,
    (look, words): (&shared::Look, &shared::Words),
    sides: Option<&Sides>,
    kit: &mut Kit,
) {
    let at = players.bounds(within);
    if let Some(view) = &players.view {
        laid::elements(commands, stage, view, within, kit);
    }
    let column = laid::scrolling(commands, stage, players, at, kit.pictures);
    let slot_at = slot.bounds(within);
    let origin = Vec2::new(slot_at.left, slot_at.top);
    // Kept within the list, which is narrower than a slot.
    let width = slot_at.width().min(laid::items(players, at).width());
    for slotted in &shown.seats {
        let seat = &slotted.seat;
        let line = commands
            .spawn((
                Laid {
                    width: Some(width),
                    height: Some(slot_at.height()),
                    ..default()
                },
                Node::default(),
                shared::slot_tip(seat, words),
                ChildOf(column),
            ))
            .id();
        let part = |name: &str| slot.child(name).map(|c| c.bounds(slot_at));
        let icon = |commands: &mut Commands, at: Rect, image: Option<Handle<Image>>| {
            // Blank until it's filled in.
            let image = ImageNode::new(image.unwrap_or(TRANSPARENT_IMAGE_HANDLE));
            (commands.spawn((
                Laid::over(at, origin),
                Node::default(),
                image.with_mode(NodeImageMode::Stretch),
                Pickable::IGNORE,
                ChildOf(line),
            )))
            .id()
        };
        if let Some(host_at) = part("HostIcon").filter(|_| seat.host) {
            icon(commands, host_at, look.host());
        }
        if let Some(status_at) = part("StatusDecal") {
            let mark = icon(commands, status_at, None);
            commands.entity(mark).insert(StandingOf(seat.client));
        }
        if let Some(name) = slot.child("NameLabel") {
            // Its side's mark in its colour, or an observer's in white, a
            // space, then the name in the label's own colour.
            let player = (seat.players.first()).and_then(|&p| sides?.player(p));
            let (mark, rgb) = match player {
                Some(player) => (glyphs.side.as_deref(), player.rgb),
                None => (glyphs.observer.as_deref(), [1.0; 3]),
            };
            let words = format!(" {}", seat.name);
            let holder = text(commands, line, (name, slot_at), origin, &words, (), kit);
            let mark = mark.and_then(|m| kit.pictures.sized(m));
            if let (Some(holder), Some((image, size))) = (holder, mark) {
                let mark = commands
                    .spawn((
                        Laid {
                            width: Some(size.x as f32),
                            height: Some(size.y as f32),
                            ..default()
                        },
                        Node::default(),
                        ImageNode::new(image).with_color(Color::srgb_from_array(rgb)),
                        Pickable::IGNORE,
                    ))
                    .id();
                commands.entity(holder).insert_children(0, &[mark]);
            }
        }
        // Only the ping's glyph, centred in its label.
        if let Some(ping) = slot.child("PingLabel") {
            let ping_at = ping.bounds(slot_at);
            let size = glyphs.ping.as_deref().and_then(|p| kit.pictures.sized(p));
            let size = size.map_or(Vec2::splat(ping_at.height()), |(_, s)| s.as_vec2());
            let centre =
                Vec2::new(ping_at.left + ping_at.right, ping_at.top + ping_at.bottom) / 2.0;
            let glyph_at = Rect {
                left: centre.x - size.x / 2.0,
                top: centre.y - size.y / 2.0,
                right: centre.x + size.x / 2.0,
                bottom: centre.y + size.y / 2.0,
            };
            let glyph = icon(commands, glyph_at, None);
            commands.entity(glyph).insert(PingGlyphOf(seat.client));
        }
        let Some(toggle) = slotted.kicks else {
            continue;
        };
        if let Some(widget) = slot.child(TOGGLE).filter(|_| toggle) {
            let client = seat.client;
            let id = shared::kick_id(client);
            let greyed = !shown.voter;
            // Placed within the slot, which the list lays.
            let moved = Rect {
                left: 0.0,
                top: 0.0,
                right: slot_at.width(),
                bottom: slot_at.height(),
            };
            (laid::button(commands, line, (widget, moved), &id, greyed, kit))
                .insert((KickOf(client), ui::Chosen(false)))
                .observe(shared::kick::<C>(client));
        }
        if let Some(votes) = slot.child("KickVotesLabel") {
            text(
                commands,
                line,
                (votes, slot_at),
                origin,
                "",
                KicksOf(seat.client),
                kit,
            );
        }
    }
}

/// What shows while the match is held: the vote to drop those holding
/// it, how it stands, and the countdown.
fn lower_panel<C: Connected>(
    commands: &mut Commands,
    stage: Entity,
    (lower, within): (&Widget, Rect),
    kit: &mut Kit,
) {
    let origin = Vec2::ZERO;
    let within = lower.bounds(within);
    // Its label shows the countdown alone, never its own word.
    if let Some(status) = lower.child("StatusLabel") {
        text(
            commands,
            stage,
            (status, within),
            origin,
            "",
            Countdown,
            kit,
        );
    }
    if let Some(toggle) = lower.child(TOGGLE) {
        (laid::button(
            commands,
            stage,
            (toggle, within),
            "connection.kick",
            false,
            kit,
        ))
        .insert((Kick, ui::Chosen(false)))
        .observe(shared::vote::<C>);
    }
    if let Some(votes) = lower.child("VotesLabel") {
        text(commands, stage, (votes, within), origin, "", Votes, kit);
    }
}

/// The chat: the whole message log, what's typed and Send.
fn chat_panel<C: Connected>(
    commands: &mut Commands,
    stage: Entity,
    (chat, within): (&Widget, Rect),
    kit: &mut Kit,
) {
    let at = chat.bounds(within);
    if let Some(view) = &chat.view {
        laid::elements(commands, stage, view, within, kit);
    }
    let column = laid::scrolling(commands, stage, chat, at, kit.pictures);
    let line = laid::viewport(chat, at).0.and_then(|v| v.find(LINE));
    let look = line.map_or_else(LogLetters::on_screen, |l| LogLetters::of(l, kit));
    let gap = lettering::Measured {
        row_gap: Some(LINE_GAP),
        ..default()
    };
    (commands.entity(column)).insert((WholeLog::default(), look, gap));
    // While there are fewer than fill it, the lines sit at its foot.
    (commands.entity(column))
        .entry::<Node>()
        .and_modify(|mut node| {
            node.min_height = percent(100);
            node.justify_content = JustifyContent::FlexEnd;
        });
    if let Some(edit) = chat.child("MessageEditbox") {
        if let Some(view) = &edit.view {
            laid::elements(commands, stage, view, at, kit);
        }
        if let Some(typed) = edit.child("Label") {
            let edit_at = edit.bounds(at);
            text(
                commands,
                stage,
                (typed, edit_at),
                Vec2::ZERO,
                "_",
                Typing,
                kit,
            );
        }
    }
    if let Some(send) = chat.child("SendButton") {
        laid::button(commands, stage, (send, at), "connection.send", false, kit)
            .observe(shared::send_pressed::<C>);
    }
}

/// A label widget's words, as `label` draws them.
fn label(
    commands: &mut Commands,
    parent: Entity,
    widget: &Widget,
    within: Rect,
    words: String,
    kit: &mut Kit,
) -> Option<Entity> {
    let part = widget.label_part()?;
    let at = part.bounds.place(widget.bounds(within));
    Some(laid::label(
        commands,
        parent,
        Laid::over(at, Vec2::ZERO),
        part,
        words,
        kit,
    ))
}

/// A label widget's `words` on one line, in its font and colour and lined
/// up as it says, placed from the corner `origin`, and `marked` for what
/// fills it in to find. Gives what holds them, if the widget has a label.
fn text(
    commands: &mut Commands,
    parent: Entity,
    (widget, within): (&Widget, Rect),
    origin: Vec2,
    words: &str,
    marked: impl Bundle,
    kit: &mut Kit,
) -> Option<Entity> {
    let part = widget.label_part()?;
    let at = part.bounds.place(widget.bounds(within));
    let font = kit.font(part);
    let colour = Color::srgb_from_array(part.colour);
    let (justify, along) = match part.justify.as_deref().map(str::to_ascii_lowercase) {
        Some(j) if j.starts_with("center") => (Justify::Center, JustifyContent::Center),
        Some(j) if j.starts_with("right") => (Justify::Right, JustifyContent::End),
        _ => (Justify::Left, JustifyContent::Start),
    };
    let holder = commands
        .spawn((
            Laid::over(at, origin),
            Node {
                justify_content: along,
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id();
    (commands.spawn((
        kit.letters.text(&font, words, colour),
        TextLayout::new(justify, LineBreak::NoWrap),
        ChildOf(holder),
    )))
    .insert(marked);
    Some(holder)
}
