//! The lobby's Random Map dialog: the random map types, the size and
//! sliders of the one picked, what it makes, and the world rules to play it
//! under, settled and taken back to the lobby on OK.

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::{Activate, ScrollArea, SliderValue, ValueChange};
use tgdata::{Id, RandomMapSetup};
use tgmap::{Brief, RandomMap, Sliders, group_scale, slider_step};

use crate::fields::Field;
use crate::lan::Staged;
use crate::lobby::{self, Lobby};
use crate::scenario::{RuleChoices, RuleField, WorldRules, rules_panel};
use crate::ui::{
    self, Chosen, Dropdown, Font, Ink, SpawnButton, Surface, called, label, layer, panel, slug,
    switch, text,
};
use crate::{Data, Screen, Side, confirm};

/// What the dialog's words are, as the game has them.
#[derive(Resource)]
pub struct Words {
    button: String,
    types: String,
    description: String,
    terrain: String,
    world_rules: String,
    map_size: String,
    size: String,
    recommended: String,
}

impl Words {
    pub fn of(strings: &tgdata::Strings) -> Self {
        let said = ui::said(strings);
        Words {
            button: said("staging_RMCButton_Client_View_text", "Random Map"),
            types: said("random_map_dialog_Child_text", "Types"),
            description: said("random_map_dialog_Child_text_2", "Description"),
            terrain: said("random_map_dialog_Child_text_3", "Terrain"),
            world_rules: said("random_map_dialog_Child_text_5", "World Rules"),
            map_size: said(
                "random_map_dialog_MapSizePanel_MapSizeLabel_Label_text",
                "Map Size",
            ),
            size: said("staging_map_preview_map_size", "Size"),
            recommended: said("staging_map_preview_recommended", "%s Recommended"),
        }
    }

    /// What the lobby's button that opens the dialog says.
    pub(crate) fn button(&self) -> String {
        self.button.clone()
    }

    /// The sides `size` is recommended for, e.g. "2-4 Recommended".
    pub(crate) fn recommended(&self, (low, high): (u32, u32)) -> String {
        let range = match low == high {
            true => low.to_string(),
            false => format!("{low}-{high}"),
        };
        self.recommended.replace("%s", &range)
    }
}

words_default!(Words);

/// The random map setups, in the order the game reads them.
#[derive(Resource)]
pub(crate) struct Setups(pub(crate) Vec<RandomMapSetup>);

impl Setups {
    fn find(&self, id: &Id) -> Option<&RandomMapSetup> {
        self.0.iter().find(|s| s.id == *id)
    }

    /// Those the dialog lists.
    fn listed(&self) -> impl Iterator<Item = &RandomMapSetup> {
        self.0.iter().filter(|s| s.listed)
    }

    /// The sides the size of `random` is recommended for.
    pub(crate) fn recommended(&self, random: &RandomMap) -> Option<(u32, u32)> {
        let setup = self.find(&random.setup)?;
        let size = setup
            .sizes
            .iter()
            .find(|z| [z.width, z.height] == random.size);
        size.map(|z| z.recommended)
    }
}

/// Each setup's settings as the dialog was last confirmed with them, and
/// the setup it was, which the player's options keep.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub(crate) struct Remembered {
    last: Option<Id>,
    setups: BTreeMap<Id, Sliders>,
}

impl Remembered {
    /// What's offered for `setup`: what was last confirmed for it, unless
    /// it has changed since.
    fn offered(&self, setup: &RandomMapSetup) -> Sliders {
        (self.setups.get(&setup.id))
            .filter(|s| s.fit(setup))
            .cloned()
            .unwrap_or_else(|| Sliders::middle(setup))
    }

    /// The setup the dialog opens on: the one confirmed last, else the
    /// first listed.
    fn opening<'s>(&self, setups: &'s Setups) -> Option<&'s RandomMapSetup> {
        let last = self.last.as_ref().and_then(|id| setups.find(id));
        last.filter(|s| s.listed).or_else(|| setups.listed().next())
    }

    /// As the options keep it.
    pub(crate) fn kept(&self) -> crate::saved::RandomMaps {
        let round = |v: f32| (f64::from(v) * 10_000.0).round() / 10_000.0;
        let setups = (self.setups.iter())
            .map(|(id, s)| {
                let kept = crate::saved::RandomMapKept {
                    size: s.size.map(round),
                    terrain: s.terrain.iter().map(|&v| round(v)).collect(),
                    groups: (s.groups.iter())
                        .map(|(g, &v)| (g.to_string(), round(v)))
                        .collect(),
                };
                (id.to_string(), kept)
            })
            .collect();
        crate::saved::RandomMaps {
            last: self.last.as_ref().map(Id::to_string),
            setups,
        }
    }

    /// Starts as `kept` has it; what no longer fits its setup is passed
    /// over as it's offered.
    pub(crate) fn take(&mut self, kept: &crate::saved::RandomMaps) {
        self.last = kept.last.as_deref().map(Id::from);
        self.setups = (kept.setups.iter())
            .map(|(id, k)| {
                let sliders = Sliders {
                    size: k.size.map(|v| v as f32),
                    terrain: k.terrain.iter().map(|&v| v as f32).collect(),
                    groups: (k.groups.iter())
                        .map(|(g, &v)| (Id::from(g.as_str()), v as f32))
                        .collect(),
                };
                (Id::from(id.as_str()), sliders)
            })
            .collect();
    }
}

/// The dialog while it's up, with what it has picked so far. Escape takes
/// it down as it does a question.
#[derive(Component)]
pub(crate) struct Rolling {
    setup: Id,
    sliders: Sliders,
    /// Whether the list of sizes is open.
    sizes_open: bool,
}

/// A type in the dialog's list, by its setup's id.
#[derive(Component)]
struct TypePick(Id);

/// Opens and closes the list of sizes.
#[derive(Component)]
struct SizeOpener;

/// A size in its list, in metres.
#[derive(Component)]
struct SizePick([f32; 2]);

/// A terrain entry's slider, by its place in the setup.
#[derive(Component)]
struct TerrainSlider(usize);

/// A group's slider, by the group as the setup writes it.
#[derive(Component)]
struct GroupSlider(Id);

/// Where the size is chosen.
#[derive(Component)]
struct SizeCell;

/// Where the sliders are.
#[derive(Component)]
struct SliderList;

/// Where the picked type is described.
#[derive(Component)]
struct Details;

pub struct RandomMapPlugin;

impl Plugin for RandomMapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Remembered>()
            .add_systems(OnEnter(Screen::Lobby), read_setups)
            .add_observer(slide)
            .add_systems(
                Update,
                (show_details, show_size, show_sliders, mark_picked)
                    .run_if(in_state(Screen::Lobby)),
            );
    }
}

fn read_setups(mut commands: Commands, data: Res<Data>, setups: Option<Res<Setups>>) {
    if setups.is_none() {
        commands.insert_resource(Setups(data.0.random_map_setups()));
    }
}

/// The world rules a setup starts from, and those it doesn't offer.
fn setup_rules(data: &Data, setup: &Id) -> (tgdata::RuleValues, Vec<Id>) {
    match Brief::random(&data.0, setup) {
        Ok(b) => (b.rules.values, b.rules.fixed),
        Err(_) => Default::default(),
    }
}

/// Puts the dialog up over the lobby, on the lobby's random map if it's
/// one, else the type confirmed last.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open(
    _: On<Activate>,
    mut commands: Commands,
    data: Res<Data>,
    lobby: Option<Res<Lobby>>,
    setups: Res<Setups>,
    remembered: Res<Remembered>,
    words: Res<Words>,
    confirm_words: Res<confirm::Words>,
) {
    let playing = (lobby.as_ref())
        .and_then(|l| l.random())
        .and_then(|r| setups.find(&r.setup));
    let Some(setup) = playing.or_else(|| remembered.opening(&setups)) else {
        warn!("there are no random map types to offer");
        return;
    };
    let (mut values, fixed) = setup_rules(&data, &setup.id);
    if let Some(lobby) = lobby.as_ref().filter(|_| playing.is_some()) {
        values.clone_from(lobby.rules());
    }
    let choices = RuleChoices {
        values,
        fixed,
        open: None,
        prefix: "random",
        laid_out_for: setup.id.to_string(),
        per_line: 1,
    };
    let root = commands
        .spawn((
            confirm::Question,
            DespawnOnExit(Screen::Lobby),
            ui::scrim(layer::DIALOG),
            Rolling {
                setup: setup.id.clone(),
                sliders: remembered.offered(setup),
                sizes_open: false,
            },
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
                    height: percent(90),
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
    let columns = commands
        .spawn((
            ChildOf(dialog),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(24),
                ..default()
            },
        ))
        .id();
    let column = |commands: &mut Commands| {
        let node = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            flex_direction: FlexDirection::Column,
            min_height: px(0),
            row_gap: px(6),
            ..default()
        };
        commands.spawn((ChildOf(columns), node)).id()
    };
    let heading = |commands: &mut Commands, parent: Entity, words: &str| {
        let words = label(words.to_string(), Font::Body, Ink::Muted);
        commands.spawn((ChildOf(parent), words));
    };
    // As the game lays it out: the types over the description on the
    // left, the size, terrain and world rules on the right.
    let left = column(&mut commands);
    heading(&mut commands, left, &words.types);
    let list = commands
        .spawn((
            ChildOf(left),
            ScrollArea,
            pane(Node {
                // Tall enough for AA's types, as the game's list is.
                flex_shrink: 0.0,
                max_height: percent(45),
                overflow: Overflow::scroll_y(),
                row_gap: px(2),
                ..default()
            }),
        ))
        .id();
    for setup in setups.listed() {
        // Close set, as the game's list is.
        let row = Node {
            justify_content: JustifyContent::Start,
            padding: UiRect::axes(px(12), px(2)),
            ..ui::padded()
        };
        commands
            .spawn((
                ChildOf(list),
                switch(row),
                children![text(setup.name.clone(), Font::Body)],
                called(format!("random.type.{}", slug(setup.id.as_str()))),
                TypePick(setup.id.clone()),
            ))
            .observe(pick_type);
    }
    heading(&mut commands, left, &words.description);
    commands.spawn((
        ChildOf(left),
        Details,
        ScrollArea,
        pane(Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_height: px(0),
            overflow: Overflow::scroll_y(),
            row_gap: px(4),
            ..default()
        }),
    ));
    let right = column(&mut commands);
    commands.spawn((
        ChildOf(right),
        Node {
            column_gap: px(16),
            align_items: AlignItems::Center,
            ..default()
        },
        // Its list opens over the sliders.
        GlobalZIndex(layer::DIALOG + 2),
        children![
            (
                label(words.map_size.clone(), Font::Body, Ink::Muted),
                Node {
                    width: px(120),
                    ..default()
                },
            ),
            (SizeCell, Node::default()),
        ],
    ));
    heading(&mut commands, right, &words.terrain);
    commands.spawn((
        ChildOf(right),
        SliderList,
        ScrollArea,
        pane(Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_height: px(0),
            overflow: Overflow::scroll_y(),
            row_gap: px(8),
            ..default()
        }),
    ));
    heading(&mut commands, right, &words.world_rules);
    commands.spawn((
        ChildOf(right),
        rules_panel(Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(8),
            ..default()
        }),
    ));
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
    let ok = confirm_words.ok.clone();
    commands.spawn_button(buttons, ok, Font::Large, "random.ok", confirm);
    let cancel = confirm_words.cancel();
    commands.spawn_button(buttons, cancel, Font::Large, "random.cancel", close);
}

/// One of the dialog's framed panes, laid out down it.
fn pane(node: Node) -> impl Bundle {
    panel(
        Surface::Panel,
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            ..node
        },
    )
}

fn pick_type(
    activate: On<Activate>,
    picks: Query<&TypePick>,
    mut rolling: Single<(&mut Rolling, &mut RuleChoices)>,
    (data, setups, remembered): (Res<Data>, Res<Setups>, Res<Remembered>),
) {
    let Ok(TypePick(id)) = picks.get(activate.entity) else {
        return;
    };
    let Some(setup) = setups.find(id) else {
        return;
    };
    let (rolling, choices) = &mut *rolling;
    if rolling.setup == *id {
        return;
    }
    rolling.setup = id.clone();
    rolling.sliders = remembered.offered(setup);
    rolling.sizes_open = false;
    // The rules start again from what this type sets.
    (choices.values, choices.fixed) = setup_rules(&data, id);
    choices.open = None;
    choices.laid_out_for = id.to_string();
}

fn open_sizes(_: On<Activate>, mut rolling: Single<&mut Rolling>) {
    rolling.sizes_open = !rolling.sizes_open;
}

fn pick_size(activate: On<Activate>, picks: Query<&SizePick>, mut rolling: Single<&mut Rolling>) {
    if let Ok(SizePick(size)) = picks.get(activate.entity) {
        rolling.sliders.size = *size;
        rolling.sizes_open = false;
    }
}

/// The value a slider moved to `share` of the way along gives, for a
/// range shown `scale` times as big, in its steps: whole ones where
/// `whole`, so a whole number of them fills it.
fn slid([low, high]: [f32; 2], scale: f32, whole: bool, share: f32) -> f32 {
    let span = (high - low) * scale;
    if span <= 0.0 {
        return low;
    }
    let step = slider_step(span, whole);
    let along = (share.clamp(0.0, 1.0) * span / step).round() * step;
    low + along.min(span) / scale
}

/// How far along `range` `value` is.
fn share([low, high]: [f32; 2], value: f32) -> f32 {
    match high > low {
        true => ((value - low) / (high - low)).clamp(0.0, 1.0),
        false => 0.0,
    }
}

/// Sets the value a terrain or group slider's moved to, in its steps.
fn slide(
    change: On<ValueChange<f32>>,
    mut commands: Commands,
    sliders: Query<(Option<&TerrainSlider>, Option<&GroupSlider>)>,
    setups: Res<Setups>,
    mut rolling: Single<&mut Rolling>,
) {
    let Ok((terrain, group)) = sliders.get(change.source) else {
        return;
    };
    let Some(setup) = setups.find(&rolling.setup) else {
        return;
    };
    let width = rolling.sliders.size[0];
    let range = if let Some(&TerrainSlider(i)) = terrain {
        let Some(brush) = setup.brushes.get(i) else {
            return;
        };
        let value = slid(brush.range, 1.0, false, change.value);
        rolling.sliders.terrain[i] = value;
        share(brush.range, value)
    } else if let Some(GroupSlider(id)) = group {
        let Some(g) = setup.groups.iter().find(|g| g.setting == *id) else {
            return;
        };
        let scale = group_scale(setup, g.area_factor, width);
        let value = slid(g.range, scale, true, change.value);
        rolling.sliders.groups.insert(id.clone(), value);
        share(g.range, value)
    } else {
        return;
    };
    commands.entity(change.source).insert(SliderValue(range));
}

/// Settles what's chosen, keeps it for next time, and takes it back to the
/// lobby, and the dialog down.
#[allow(clippy::too_many_arguments)]
fn confirm(
    _: On<Activate>,
    mut commands: Commands,
    rolling: Single<(Entity, &Rolling, &RuleChoices)>,
    (data, asked, setups): (Res<Data>, Res<Side>, Res<Setups>),
    mut remembered: ResMut<Remembered>,
    lobby: Option<ResMut<Lobby>>,
    staged: Option<ResMut<Staged>>,
    (world_rules, typed): (Res<WorldRules>, Query<(&RuleField, &Field)>),
) {
    let (root, rolling, choices) = *rolling;
    let Some(setup) = setups.find(&rolling.setup) else {
        return;
    };
    // The values not offered are this machine's own draw, not the match's.
    let mut numbers = crate::random::Random::of_launch();
    let random = RandomMap::settle(setup, &rolling.sliders, || numbers.next());
    remembered.last = Some(setup.id.clone());
    (remembered.setups).insert(setup.id.clone(), rolling.sliders.clone());
    let rules = choices.settled(&world_rules, &typed);
    let map = (setup.name.clone(), Some(random));
    lobby::play(&mut commands, &data, (*asked, lobby), staged, map, rules);
    commands.entity(root).despawn();
}

fn close(_: On<Activate>, mut commands: Commands, rolling: Single<Entity, With<Rolling>>) {
    commands.entity(*rolling).despawn();
}

/// The size as "W x H", in whole metres.
fn size_words([w, h]: [f32; 2]) -> String {
    format!("{} x {}", w as u32, h as u32)
}

/// Shows the size chosen, with its list while that's open.
fn show_size(
    mut commands: Commands,
    rolling: Single<&Rolling, Changed<Rolling>>,
    cell: Single<Entity, With<SizeCell>>,
    setups: Res<Setups>,
) {
    let Some(setup) = setups.find(&rolling.setup) else {
        return;
    };
    commands.entity(*cell).despawn_children();
    let sizes = setup.sizes.iter().map(|z| {
        let size = [z.width, z.height];
        let key = format!("{}x{}", z.width as u32, z.height as u32);
        (key, SizePick(size), size_words(size))
    });
    let list = Dropdown {
        id: "random.size".into(),
        row: *cell,
        width: px(160),
        label: size_words(rolling.sliders.size).into(),
        open: rolling.sizes_open,
    };
    list.spawn(&mut commands, SizeOpener, open_sizes, sizes, pick_size);
}

/// Lays out a slider for each terrain entry and group the type offers, at
/// what's chosen. Laid out afresh only once the type or size changes, so
/// as not to take a slider from under the person using it.
fn show_sliders(
    mut commands: Commands,
    rolling: Single<(Entity, &Rolling), Changed<Rolling>>,
    list: Single<Entity, With<SliderList>>,
    (data, setups): (Res<Data>, Res<Setups>),
    mut shown: Local<Option<(Entity, Id, [u32; 2])>>,
) {
    let (dialog, rolling) = *rolling;
    let size = rolling.sliders.size.map(|v| v as u32);
    let now = Some((dialog, rolling.setup.clone(), size));
    if *shown == now {
        return;
    }
    *shown = now;
    let Some(setup) = setups.find(&rolling.setup) else {
        return;
    };
    let list = *list;
    commands.entity(list).despawn_children();
    let terrains = data.0.painted_terrains();
    let row = |commands: &mut Commands, name: String, locked: bool, slider: Entity| {
        let ink = if locked { Ink::Muted } else { Ink::Body };
        let row = Node {
            column_gap: px(16),
            align_items: AlignItems::Center,
            ..default()
        };
        let name = (
            label(name, Font::Body, ink),
            Node {
                width: px(180),
                ..default()
            },
        );
        commands
            .spawn((ChildOf(list), row, children![name]))
            .add_child(slider);
    };
    let slider = |commands: &mut Commands, at: f32, locked: bool, id: String| {
        let node = Node {
            flex_grow: 1.0,
            ..default()
        };
        let mut slider = commands.spawn((ui::slider(node, at), called(id)));
        if locked {
            slider.insert(InteractionDisabled);
        }
        slider.id()
    };
    // Numbered as they're shown, from 1.
    let shown = setup.brushes.iter().enumerate().filter(|(_, b)| b.shown);
    for (n, (i, brush)) in shown.enumerate() {
        let name = (terrains.get(&brush.terrain))
            .map_or_else(|| brush.terrain.to_string(), |t| t.name.clone());
        let value = rolling.sliders.terrain.get(i).copied().unwrap_or_default();
        let id = format!("random.terrain.{}", n + 1);
        let at = slider(&mut commands, share(brush.range, value), brush.locked, id);
        commands.entity(at).insert(TerrainSlider(i));
        row(&mut commands, name, brush.locked, at);
    }
    // Doodad groups, then actor groups, each once.
    let mut groups: Vec<_> = setup.groups.iter().filter(|g| g.shown).collect();
    groups.sort_by_key(|g| g.actor);
    groups.dedup_by(|a, b| a.setting == b.setting);
    for g in groups {
        let value = (rolling.sliders.groups.get(&g.setting))
            .copied()
            .unwrap_or_default();
        let id = format!("random.group.{}", slug(g.setting.as_str()));
        let at = slider(&mut commands, share(g.range, value), g.locked, id);
        commands.entity(at).insert(GroupSlider(g.setting.clone()));
        row(&mut commands, g.name.clone(), g.locked, at);
    }
}

/// Describes the type picked, at the size chosen, as the game does: its
/// name, size, the sides it's recommended for and has, and its story.
fn show_details(
    mut commands: Commands,
    rolling: Single<(Entity, &Rolling), Changed<Rolling>>,
    details: Single<Entity, With<Details>>,
    (data, setups, words): (Res<Data>, Res<Setups>, Res<Words>),
    gem: Res<ui::Gem>,
    mut shown: Local<Option<(Entity, Id, [u32; 2])>>,
) {
    let (dialog, rolling) = *rolling;
    let size = rolling.sliders.size;
    let now = Some((dialog, rolling.setup.clone(), size.map(|v| v as u32)));
    if *shown == now {
        return;
    }
    *shown = now;
    let details = *details;
    commands.entity(details).despawn_children();
    let Some(setup) = setups.find(&rolling.setup) else {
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
    commands.spawn((ChildOf(details), text(setup.name.clone(), Font::Large)));
    let [w, h] = size.map(|v| v as u32);
    row(&mut commands, &words.size, format!("{w}x{h}"));
    let sized = setup.sizes.iter().find(|z| [z.width, z.height] == size);
    if let Some(sized) = sized {
        row(&mut commands, "Sides", words.recommended(sized.recommended));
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
    if let Ok(brief) = Brief::random(&data.0, &setup.id) {
        for player in brief.sides().filter(|p| p.playable) {
            commands.spawn((
                ChildOf(marks),
                Node {
                    column_gap: px(8),
                    align_items: AlignItems::Center,
                    ..default()
                },
                children![
                    lobby::side_mark(&gem, player),
                    text(player.name.clone(), Font::Body)
                ],
            ));
        }
    }
    if !setup.description.is_empty() {
        commands.spawn((
            ChildOf(details),
            text(setup.description.clone(), Font::Body),
        ));
    }
}

fn mark_picked(
    rolling: Option<Single<&Rolling, Changed<Rolling>>>,
    mut types: Query<(&TypePick, &mut Chosen)>,
) {
    let Some(rolling) = rolling else {
        return;
    };
    for (pick, mut chosen) in &mut types {
        chosen.set_if_neq(Chosen(pick.0 == rolling.setup));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terrain_slider_steps_in_tenths_or_wholes_of_its_range() {
        assert_eq!(slid([0.0, 20.0], 1.0, false, 0.26), 5.0);
        assert_eq!(slid([0.0, 20.0], 1.0, false, 1.0), 20.0);
        assert!((slid([0.2, 0.8], 1.0, false, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(slid([3.0, 3.0], 1.0, false, 0.7), 3.0);
    }

    #[test]
    fn a_group_slider_steps_in_wholes_of_its_scaled_range() {
        // Shown twice as big, 0 to 10 spans 20, so a step is half a value.
        assert_eq!(slid([0.0, 10.0], 2.0, true, 0.33), 3.5);
        assert_eq!(slid([0.0, 10.0], 2.0, true, 1.0), 10.0);
    }

    #[test]
    fn sides_recommended_are_a_range_or_one_number() {
        let words = Words::default();
        assert_eq!(words.recommended((2, 4)), "2-4 Recommended");
        assert_eq!(words.recommended((4, 4)), "4 Recommended");
    }

    #[test]
    fn settings_remembered_are_kept_and_taken_back() {
        let sliders = Sliders {
            size: [384.0, 384.0],
            terrain: vec![1.5, 0.3, 7.0],
            groups: BTreeMap::from([(Id::from("trees"), 4.5)]),
        };
        let remembered = Remembered {
            last: Some(Id::from("rmc_france")),
            setups: BTreeMap::from([(Id::from("rmc_france"), sliders)]),
        };
        let text = toml::to_string(&remembered.kept()).unwrap();
        // Written as they read, not as single precision widens them.
        assert!(text.contains("terrain = [1.5, 0.3, 7.0]"), "{text}");
        let mut taken = Remembered::default();
        taken.take(&toml::from_str(&text).unwrap());
        assert_eq!(taken, remembered);
    }
}
