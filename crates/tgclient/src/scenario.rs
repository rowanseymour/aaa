//! The lobby's scenario map dialog: the maps to play, what the one picked
//! is, and the world rules to play it under, taken back to the lobby on
//! Load.

use bevy::ecs::system::If;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ScrollArea, SliderValue, ValueChange};
use tgdata::{Id, LobbyRule, RuleKind, RuleValues};
use tgmap::Brief;

use crate::fields::{Field, field};
use crate::lan::Staged;
use crate::lobby::{self, Lobby};
use crate::ui::{
    self, Chosen, Dropdown, Font, Ink, SpawnButton, Surface, called, label, layer, panel, slug,
    switch, text,
};
use crate::{Data, Screen, Side, confirm};

/// The dialog while it's up, with what it has picked so far. Escape takes
/// it down as it does a question.
#[derive(Component)]
pub(crate) struct Picking {
    map: String,
    brief: Result<Brief, String>,
}

/// The world rules a dialog sets, on the dialog: this one's, or the
/// random map dialog's.
#[derive(Component)]
pub(crate) struct RuleChoices {
    /// What the world rules are set to, those typed in aside, which are
    /// read as the dialog is confirmed.
    pub(crate) values: RuleValues,
    /// The rules not offered.
    pub(crate) fixed: Vec<Id>,
    /// The world rule whose list of choices is open.
    pub(crate) open: Option<Id>,
    /// What the buttons' ids start with, e.g. `scenario`.
    pub(crate) prefix: &'static str,
    /// What the rules are laid out for, such as the map: they're laid out
    /// afresh only once it changes.
    pub(crate) laid_out_for: String,
    /// How many rules a line of the panel holds.
    pub(crate) per_line: u16,
}

impl RuleChoices {
    /// The rules as they're set, with what's typed in `typed`, less those
    /// not offered.
    pub(crate) fn settled(
        &self,
        world_rules: &WorldRules,
        typed: &Query<(&RuleField, &Field)>,
    ) -> RuleValues {
        let mut rules = self.values.clone();
        for (RuleField(id), field) in typed {
            let Some(rule) = world_rules.0.iter().find(|r| r.id == *id) else {
                continue;
            };
            let max = match rule.kind {
                RuleKind::Typed { max } => max,
                _ => u32::MAX,
            };
            // Left empty, it's left as the map has it.
            match tgdata::number(&field.text) {
                Some(n) => rules.insert(id.clone(), n.min(max).to_string()),
                None => rules.remove(id),
            };
        }
        // What the map fixes is played as it has it.
        for id in &self.fixed {
            rules.remove(id);
        }
        rules
    }
}

/// The world rules the dialog offers, in the order the data has them.
#[derive(Resource)]
pub(crate) struct WorldRules(Vec<LobbyRule>);

impl WorldRules {
    /// What each rule is called and what it's set to in `values`.
    pub(crate) fn shown(&self, values: &RuleValues) -> Vec<(String, String)> {
        (self.0.iter())
            .map(|rule| (rule.name.clone(), rule.shown(values)))
            .collect()
    }
}

/// A map in the dialog's list, by archive path.
#[derive(Component)]
struct MapPick(String);

/// A choice of a world rule, by the rule's id.
#[derive(Component)]
struct RulePick(Id, String);

/// Where a world rule of choices shows what it's set to, by its id.
#[derive(Component)]
struct ChoiceCell(Id);

/// The box a world rule's number is typed in, by the rule's id.
#[derive(Component)]
pub(crate) struct RuleField(Id);

/// The slider a world rule's number is set on, by the rule's id.
#[derive(Component)]
struct RuleSlider(Id);

/// Says what a world rule on a slider is set to, by its id.
#[derive(Component)]
struct SlidValue(Id);

/// Opens and closes a world rule's list of choices, by its id.
#[derive(Component)]
struct RuleOpener(Id);

/// Where the picked map is described.
#[derive(Component)]
struct Details;

/// Where the world rules are set.
#[derive(Component)]
pub(crate) struct Rules;

pub struct ScenarioPlugin;

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Lobby), read_rules)
            .add_observer(slide)
            .add_systems(
                Update,
                (
                    show_details,
                    // Laid out afresh before what's in it is shown, so it
                    // isn't shown in what's gone.
                    (show_rules, show_choices, show_slid).chain(),
                    mark_picked,
                )
                    .run_if(in_state(Screen::Lobby)),
            );
    }
}

fn read_rules(mut commands: Commands, data: Res<Data>, rules: Option<Res<WorldRules>>) {
    if rules.is_none() {
        commands.insert_resource(WorldRules(data.0.lobby_rules()));
    }
}

/// Puts the dialog up over the lobby, at the lobby's map and rules, or
/// at the first map where the lobby's is a random map.
pub(crate) fn open(
    _: On<Activate>,
    mut commands: Commands,
    data: Res<Data>,
    lobby: Option<Res<Lobby>>,
    words: Res<confirm::Words>,
) {
    let lobby = lobby.filter(|l| l.random().is_none());
    let map = match &lobby {
        Some(l) => l.map().to_string(),
        None => lobby::first_scenario(&data).unwrap_or_default(),
    };
    let brief = Brief::load(&data.0, &map);
    let rules = match (&lobby, &brief) {
        (Some(l), _) => l.rules().clone(),
        (None, Ok(b)) => b.rules.values.clone(),
        (None, Err(_)) => RuleValues::new(),
    };
    let fixed = (brief.as_ref()).map_or_else(|_| Vec::new(), |b| b.rules.fixed.clone());
    let choices = RuleChoices {
        values: rules,
        fixed,
        open: None,
        prefix: "scenario",
        laid_out_for: map.clone(),
        // Two to a line, as the game has them.
        per_line: 2,
    };
    let root = commands
        .spawn((
            confirm::Question,
            DespawnOnExit(Screen::Lobby),
            ui::scrim(layer::DIALOG),
            Picking { brief, map },
            choices,
        ))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            panel(
                Surface::Panel,
                Node {
                    width: px(960),
                    max_width: percent(95),
                    height: percent(85),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(24)),
                    row_gap: px(16),
                    border: UiRect::all(px(1)),
                    ..default()
                },
            ),
            ui::Edge::Card,
        ))
        .id();
    let top = commands
        .spawn((
            ChildOf(dialog),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(16),
                ..default()
            },
        ))
        .id();
    let list = commands
        .spawn((
            ChildOf(top),
            ScrollArea,
            panel(
                Surface::Panel,
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    flex_direction: FlexDirection::Column,
                    overflow: Overflow::scroll_y(),
                    min_height: px(0),
                    padding: UiRect::all(px(12)),
                    row_gap: px(2),
                    ..default()
                },
            ),
        ))
        .id();
    let mut maps: Vec<(String, String)> = (lobby::scenarios(&data).into_iter())
        .map(|name| {
            let shown = Brief::load(&data.0, &name)
                .map_or_else(|_| tgdata::map_title(&name).to_string(), |b| b.name);
            (shown, name)
        })
        .collect();
    // The game lists them by the name it shows, not the file's.
    maps.sort_by_cached_key(|(shown, name)| (shown.to_lowercase(), name.to_lowercase()));
    for (shown, name) in maps {
        let row = Node {
            justify_content: JustifyContent::Start,
            ..ui::padded()
        };
        commands
            .spawn((
                ChildOf(list),
                switch(row),
                children![text(shown, Font::Body)],
                called(format!("scenario.map.{}", slug(tgdata::map_title(&name)))),
                MapPick(name),
            ))
            .observe(pick_map);
    }
    commands.spawn((
        ChildOf(top),
        Details,
        panel(
            Surface::Panel,
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::clip_y(),
                padding: UiRect::all(px(12)),
                row_gap: px(4),
                ..default()
            },
        ),
    ));
    let node = Node {
        flex_wrap: FlexWrap::Wrap,
        padding: UiRect::all(px(12)),
        row_gap: px(8),
        ..default()
    };
    commands.spawn((ChildOf(dialog), rules_panel(node)));
    let buttons = commands
        .spawn((
            ChildOf(dialog),
            Node {
                justify_content: JustifyContent::End,
                column_gap: px(16),
                ..default()
            },
        ))
        .id();
    commands.spawn_button(buttons, "Load", Font::Large, "scenario.load", load);
    commands.spawn_button(
        buttons,
        words.cancel(),
        Font::Large,
        "scenario.cancel",
        close,
    );
}

fn pick_map(
    activate: On<Activate>,
    picks: Query<&MapPick>,
    mut picking: Single<(&mut Picking, &mut RuleChoices)>,
    data: Res<Data>,
) {
    if let Ok(MapPick(name)) = picks.get(activate.entity) {
        let (picking, choices) = &mut *picking;
        picking.brief = Brief::load(&data.0, name);
        picking.map.clone_from(name);
        // The rules start again from what this map stores.
        let brief = picking.brief.as_ref().ok();
        choices.values = brief.map(|b| b.rules.values.clone()).unwrap_or_default();
        choices.fixed = brief.map(|b| b.rules.fixed.clone()).unwrap_or_default();
        choices.open = None;
        choices.laid_out_for.clone_from(name);
    }
}

/// The panel a dialog's world rules are laid out in, as `node` places it.
pub(crate) fn rules_panel(node: Node) -> impl Bundle {
    (
        Rules,
        ui::panel(Surface::Panel, node),
        // Its lists open over what's under it.
        GlobalZIndex(layer::DIALOG + 1),
    )
}

fn open_choices(
    activate: On<Activate>,
    openers: Query<&RuleOpener>,
    mut choices: Single<&mut RuleChoices>,
) {
    if let Ok(RuleOpener(rule)) = openers.get(activate.entity) {
        choices.open = match choices.open.as_ref() == Some(rule) {
            true => None,
            false => Some(rule.clone()),
        };
    }
}

fn pick_choice(
    activate: On<Activate>,
    picks: Query<&RulePick>,
    mut choices: Single<&mut RuleChoices>,
) {
    if let Ok(RulePick(rule, choice)) = picks.get(activate.entity) {
        choices.values.insert(rule.clone(), choice.clone());
        choices.open = None;
    }
}

/// Takes the picked map and rules back to the lobby, and the dialog down.
fn load(
    _: On<Activate>,
    mut commands: Commands,
    picking: Single<(Entity, &Picking, &RuleChoices)>,
    (data, asked): (Res<Data>, Res<Side>),
    (lobby, nickname): (Option<ResMut<Lobby>>, Res<crate::Nickname>),
    staged: Option<ResMut<Staged>>,
    (world_rules, typed): (Res<WorldRules>, Query<(&RuleField, &Field)>),
) {
    let (root, picking, choices) = *picking;
    let rules = choices.settled(&world_rules, &typed);
    lobby::play(
        &mut commands,
        &data,
        (*asked, lobby),
        staged,
        (picking.map.clone(), None, None),
        (rules, &nickname.0),
    );
    commands.entity(root).despawn();
}

fn close(_: On<Activate>, mut commands: Commands, picking: Single<Entity, With<Picking>>) {
    commands.entity(*picking).despawn();
}

/// Describes the picked map as the game does: its name, file, size, sides
/// and story.
fn show_details(
    mut commands: Commands,
    picking: Single<(Entity, &Picking), Changed<Picking>>,
    details: Single<Entity, With<Details>>,
    gem: Res<ui::Gem>,
    mut shown: Local<Option<(Entity, String)>>,
) {
    let (dialog, picking) = *picking;
    // Only a map picked changes what's described.
    let now = Some((dialog, picking.map.clone()));
    if *shown == now {
        return;
    }
    *shown = now;
    let details = *details;
    commands.entity(details).despawn_children();
    let file = picking.map.rsplit('/').next().unwrap_or(&picking.map);
    let Ok(brief) = &picking.brief else {
        commands.spawn((ChildOf(details), text(file.to_string(), Font::Large)));
        return;
    };
    let row = |commands: &mut Commands, name: &str, value: String| {
        commands.spawn((
            ChildOf(details),
            Node {
                column_gap: px(16),
                ..default()
            },
            children![
                (
                    label(name.to_string(), Font::Body, Ink::Muted),
                    Node {
                        width: px(160),
                        ..default()
                    },
                ),
                text(value, Font::Body),
            ],
        ));
    };
    commands.spawn((ChildOf(details), text(brief.name.clone(), Font::Large)));
    row(&mut commands, "File", file.to_string());
    if let Some([w, h]) = brief.size {
        row(&mut commands, "Size", format!("{w}x{h}"));
    }
    let sides = brief.sides().count();
    if sides > 0 {
        row(&mut commands, "Sides", format!("1-{sides}"));
    }
    let marks = commands
        .spawn((
            ChildOf(details),
            Node {
                flex_direction: FlexDirection::Column,
                margin: UiRect::vertical(px(8)),
                row_gap: px(2),
                ..default()
            },
        ))
        .id();
    for (i, player) in brief.sides().enumerate() {
        commands.spawn((
            ChildOf(marks),
            Node {
                column_gap: px(8),
                align_items: AlignItems::Center,
                ..default()
            },
            children![
                lobby::side_mark(&gem, player),
                text(format!("Side {}", i + 1), Font::Body)
            ],
        ));
    }
    if !brief.description.is_empty() {
        commands.spawn((
            ChildOf(details),
            text(brief.description.clone(), Font::Body),
        ));
    }
}

/// A world rule's row in `panel`: its name, and what sets it, at what
/// `values` set it to.
fn rule_row(
    commands: &mut Commands,
    panel: Entity,
    rule: &LobbyRule,
    (values, prefix, per_line): (&RuleValues, &str, u16),
) {
    let row = commands
        .spawn((
            ChildOf(panel),
            Node {
                width: percent(100.0 / f32::from(per_line.max(1))),
                column_gap: px(16),
                align_items: AlignItems::Center,
                ..default()
            },
            children![(
                label(rule.name.clone(), Font::Body, Ink::Muted),
                Node {
                    width: px(180),
                    ..default()
                },
            )],
        ))
        .id();
    let id = format!("{prefix}.{}", slug(rule.id.as_str()));
    let value = rule.value(values);
    match rule.kind {
        RuleKind::Choice(_) => {
            commands.spawn((ChildOf(row), ChoiceCell(rule.id.clone()), Node::default()));
        }
        RuleKind::Typed { max } => {
            let longest = max.to_string().len();
            let shown = tgdata::number(value).map_or_else(String::new, |n| n.to_string());
            let typing = Field {
                digits: true,
                ..Field::new(shown, longest)
            };
            commands.spawn((
                ChildOf(row),
                field(typing, px(200)),
                RuleField(rule.id.clone()),
                called(id),
            ));
        }
        RuleKind::Slid { min, max, .. } => {
            let at = tgdata::number(value).unwrap_or(min);
            let share = match max > min {
                true => (at.clamp(min, max) - min) as f32 / (max - min) as f32,
                false => 0.0,
            };
            let node = Node {
                width: px(160),
                ..default()
            };
            commands.spawn((
                ChildOf(row),
                ui::slider(node, share),
                RuleSlider(rule.id.clone()),
                called(id),
            ));
            commands.spawn((
                ChildOf(row),
                SlidValue(rule.id.clone()),
                text(at.to_string(), Font::Body),
            ));
        }
    }
}

/// Sets the world rule a slider's moved to, in its steps.
fn slide(
    change: On<ValueChange<f32>>,
    mut commands: Commands,
    sliders: Query<&RuleSlider>,
    // Before any lobby there's no slider of its, nor rules.
    If(world_rules): If<Res<WorldRules>>,
    mut choices: Single<&mut RuleChoices>,
) {
    let Ok(RuleSlider(id)) = sliders.get(change.source) else {
        return;
    };
    let Some(rule) = world_rules.0.iter().find(|r| r.id == *id) else {
        return;
    };
    let RuleKind::Slid { min, max, step } = rule.kind else {
        return;
    };
    let span = max.saturating_sub(min);
    let raw = min as f32 + change.value.clamp(0.0, 1.0) * span as f32;
    let at = (min + ((raw - min as f32) / step as f32).round() as u32 * step).min(max);
    let share = match span {
        0 => 0.0,
        _ => (at - min) as f32 / span as f32,
    };
    commands.entity(change.source).insert(SliderValue(share));
    choices.values.insert(id.clone(), at.to_string());
}

/// Lays out a dialog's world rules, each as it's set, but for those not
/// offered. Laid out afresh only when what they're for changes, so as not
/// to take a slider or a box from under the person using it.
fn show_rules(
    mut commands: Commands,
    choices: Single<(Entity, &RuleChoices), Changed<RuleChoices>>,
    panel: Single<Entity, With<Rules>>,
    world_rules: Res<WorldRules>,
    mut shown: Local<Option<(Entity, String)>>,
) {
    let (dialog, choices) = *choices;
    let now = Some((dialog, choices.laid_out_for.clone()));
    if *shown == now {
        return;
    }
    *shown = now;
    let panel = *panel;
    commands.entity(panel).despawn_children();
    let offered = world_rules
        .0
        .iter()
        .filter(|r| !choices.fixed.contains(&r.id));
    for rule in offered {
        let at = (&choices.values, choices.prefix, choices.per_line);
        rule_row(&mut commands, panel, rule, at);
    }
}

/// Says what each world rule on a slider is set to.
fn show_slid(
    choices: Single<&RuleChoices, Changed<RuleChoices>>,
    world_rules: Res<WorldRules>,
    mut values: Query<(&SlidValue, &mut Text)>,
) {
    for (SlidValue(id), mut text) in &mut values {
        if let Some(rule) = world_rules.0.iter().find(|r| r.id == *id) {
            text.0 = rule.shown(&choices.values);
        }
    }
}

/// What each world rule of choices is set to, with its list of them while
/// that's open.
fn show_choices(
    mut commands: Commands,
    choices: Single<Ref<RuleChoices>>,
    cells: Query<(Entity, Ref<ChoiceCell>)>,
    world_rules: Res<WorldRules>,
) {
    for (cell, chosen) in &cells {
        if !choices.is_changed() && !chosen.is_added() {
            continue;
        }
        let ChoiceCell(id) = &*chosen;
        let Some(rule) = world_rules.0.iter().find(|r| r.id == *id) else {
            continue;
        };
        let RuleKind::Choice(offered) = &rule.kind else {
            continue;
        };
        commands.entity(cell).despawn_children();
        let picks = offered.iter().map(|c| {
            let pick = RulePick(rule.id.clone(), c.id.to_string());
            (slug(c.id.as_str()), pick, c.name.clone())
        });
        let list = Dropdown {
            id: format!("{}.{}", choices.prefix, slug(rule.id.as_str())),
            row: cell,
            width: px(200),
            label: rule.shown(&choices.values).into(),
            open: choices.open.as_ref() == Some(&rule.id),
        };
        let opener = RuleOpener(rule.id.clone());
        list.spawn(&mut commands, opener, open_choices, picks, pick_choice);
    }
}

fn mark_picked(
    picking: Option<Single<&Picking, Changed<Picking>>>,
    mut maps: Query<(&MapPick, &mut Chosen)>,
) {
    let Some(picking) = picking else {
        return;
    };
    for (pick, mut chosen) in &mut maps {
        chosen.set_if_neq(Chosen(pick.0 == picking.map));
    }
}
