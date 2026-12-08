//! The world map: its territories drawn in their owners' colours, the
//! armies standing in them, and the interface the player plays it from:
//! the date, whose turn it is and their money along the top, what's
//! selected, the shop, and the log.

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use tgck::map::{Detail, Head, Placement, Thing};
use tgdata::{Id, TerritoryKind};
use tgrender::MapAssets;
use tgrender::camera::{self, RtsCamera};
use tgrender::models::Models;
use tgrender::space::world;
use tgsim::metagame::{Army, ArmyId, Place, Side};

use super::{Definitions, LineKind, WorldWar, date_label};
use crate::ui::{
    Blocks, Font, Ink, Panels, SpawnButton, Surface, called, coloured, disabled, label, panel,
};
use crate::{Data, Screen, confirm};

pub struct WorldMapPlugin;

impl Plugin for WorldMapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            .init_resource::<ShopOpen>()
            .add_systems(
                OnEnter(Screen::WorldMap),
                setup.after(crate::backdrop::clear),
            )
            .add_systems(OnExit(Screen::WorldMap), leave)
            .add_systems(
                Update,
                (
                    play_computers,
                    click,
                    (draw_territories, draw_armies),
                    mark_selection,
                    spawn_interface.run_if(
                        resource_exists_and_changed::<WorldWar>
                            .or_else(resource_changed::<Selection>)
                            .or_else(resource_changed::<ShopOpen>),
                    ),
                )
                    .chain()
                    .run_if(in_state(Screen::WorldMap))
                    .run_if(resource_exists::<WorldWar>),
            );
    }
}

/// What's selected on the map.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub(crate) enum Selection {
    #[default]
    Nothing,
    Territory(Place),
    Army(ArmyId),
}

/// Whether the shop is open.
#[derive(Resource, Default)]
pub(crate) struct ShopOpen(pub(crate) bool);

/// The models the map is drawn with.
#[derive(Resource)]
struct MapModels(Models);

/// Which territory each pixel of the minimap is, by its alpha, for what's
/// under the pointer.
#[derive(Resource)]
struct Regions {
    size: [u32; 2],
    alphas: Vec<u8>,
}

/// A territory's model, and the owner it's drawn for.
#[derive(Component)]
struct TerritoryModel {
    place: Place,
    owner: Option<Side>,
}

/// An army's model.
#[derive(Component)]
struct ArmyModel;

/// Everything the map's interface shows, spawned again as it changes.
#[derive(Component)]
struct Interface;

/// What unowned territories are painted as.
const UNOWNED: u32 = 0;
/// How far the camera stands from where it looks, and how far down it
/// looks.
const DISTANCE: f32 = 32.0;
const PITCH: f32 = 55.0;

/// The colour a side's things are painted with, by [`Models`]' owner.
fn painted(side: Side) -> u32 {
    side as u32 + 1
}

/// A thing at a map point, unturned, as the map's models and armies are
/// drawn: facing south, toward the camera.
fn thing(template: &str, id: u32, [x, y]: [f32; 2]) -> Thing {
    Thing {
        head: Head {
            template: template.to_string(),
            class: tgck::map::ACTOR,
            id,
            name: String::new(),
            created: 0.0,
            position: [x, y, 0.0],
            facing: [0.0, -1.0, 0.0],
            flags: 0,
        },
        placement: Placement {
            scale: 1.0,
            variation: -1,
            seen_by: 0,
            remembered: Vec::new(),
        },
        detail: Detail::None,
    }
}

fn setup(
    mut commands: Commands,
    war: Res<WorldWar>,
    definitions: Res<Definitions>,
    data: Res<Data>,
    formats: Res<CompressedImageFormatSupport>,
    mut selection: ResMut<Selection>,
    mut shop: ResMut<ShopOpen>,
) {
    *selection = Selection::Nothing;
    shop.0 = false;
    let rules = &war.campaign.rules;
    let start = (rules.sides[war.player()].capital)
        .map_or([war.map.size[0] / 2.0, war.map.size[1] / 2.0], |c| {
            war.map.territories[c].location
        });
    let cam = RtsCamera {
        yaw: 0.0,
        pitch: PITCH.to_radians(),
        distance: DISTANCE,
        free: true,
        letter_keys: false,
        planes: [0.5, 1000.0],
        ..RtsCamera::new(world(start[0], start[1], 0.0))
    };
    let camera = camera::spawn(&mut commands, cam);
    commands
        .entity(camera)
        .insert(DespawnOnExit(Screen::WorldMap));
    commands.spawn((
        DirectionalLight {
            illuminance: 6000.0,
            ..default()
        },
        Transform::from_xyz(1.0, 3.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        DespawnOnExit(Screen::WorldMap),
    ));
    commands.insert_resource(GlobalAmbientLight {
        brightness: 600.0,
        ..default()
    });
    let game = &data.0;
    let mut models = Models::new(game.clone(), formats.0, &[], false, "");
    models.set_colour(UNOWNED, [1.0; 3]);
    for side in 0..rules.sides.len() {
        models.set_colour(painted(side), war.colour(&definitions, side));
    }
    commands.insert_resource(MapModels(models));
    let minimap = war.map.minimap.as_deref();
    let image = minimap.and_then(|p| tgrender::textures::read(game, p, formats.0, false));
    match image {
        Some(image) => commands.insert_resource(regions(&image)),
        None => warn!("World War II: no minimap to tell territories apart by"),
    }
}

fn regions(image: &Image) -> Regions {
    let size = [image.width(), image.height()];
    let mut alphas = Vec::with_capacity((size[0] * size[1]) as usize);
    for y in 0..size[1] {
        for x in 0..size[0] {
            let alpha = image.get_color_at(x, y).map_or(0.0, |c| c.alpha());
            alphas.push((alpha * 255.0).round() as u8);
        }
    }
    Regions { size, alphas }
}

fn leave(mut commands: Commands) {
    commands.remove_resource::<MapModels>();
    commands.remove_resource::<Regions>();
    commands.remove_resource::<WorldWar>();
    commands.insert_resource(GlobalAmbientLight::default());
}

/// The computer sides have no player of their own yet: each ends its turn
/// as it comes.
fn play_computers(mut war: ResMut<WorldWar>, data: Res<Data>) {
    let player = war.player();
    if war.campaign.turn == player || war.campaign.winner.is_some() {
        return;
    }
    let strings = data.0.strings();
    for _ in 0..war.campaign.sides.len() {
        let turn = war.campaign.turn;
        if turn == player || war.tell(&strings, |c| c.end_turn(turn)).is_err() {
            break;
        }
    }
}

/// The territory at a point on the map, by the minimap's alpha there, or
/// else the smallest whose bounds hold it.
fn territory_at(war: &WorldWar, regions: Option<&Regions>, [x, y]: [f32; 2]) -> Option<Place> {
    let [w, h] = war.map.size;
    let by_alpha = regions.and_then(|r| {
        let px = ((x / w) * r.size[0] as f32).floor();
        let py = ((1.0 - y / h) * r.size[1] as f32).floor();
        if px < 0.0 || py < 0.0 || px >= r.size[0] as f32 || py >= r.size[1] as f32 {
            return None;
        }
        let alpha = r.alphas[py as usize * r.size[0] as usize + px as usize];
        (war.map.territories.iter()).position(|t| t.minimap_alpha == Some(alpha))
    });
    // A sea or the border is nowhere to pick, though land's bounds take
    // it in.
    if let Some(p) = by_alpha {
        let kind = war.map.territories[p].kind;
        return matches!(kind, TerritoryKind::Normal | TerritoryKind::Alias).then_some(p);
    }
    by_alpha.or_else(|| {
        let area = |p: &Place| {
            let [[x0, y0], [x1, y1]] = war.map.territories[*p].bounds;
            (x1 - x0) * (y1 - y0)
        };
        (0..war.map.territories.len())
            .filter(|&p| {
                let t = &war.map.territories[p];
                let [[x0, y0], [x1, y1]] = t.bounds;
                matches!(t.kind, TerritoryKind::Normal | TerritoryKind::Alias)
                    && (x0..=x1).contains(&x)
                    && (y0..=y1).contains(&y)
            })
            .min_by(|a, b| area(a).total_cmp(&area(b)))
    })
}

/// Where the armies standing in `place` are drawn, in the order they came:
/// at its slots, then in rings around the first.
fn spots(war: &WorldWar, place: Place, count: usize) -> Vec<[f32; 2]> {
    let t = &war.map.territories[place];
    let [x, y] = t.location;
    let slots = match t.slots.is_empty() {
        true => vec![[0.0, 0.0]],
        false => t.slots.clone(),
    };
    let spacing = if t.spacing > 0.0 { t.spacing } else { 1.5 };
    let mut out: Vec<[f32; 2]> = slots.iter().map(|[sx, sy]| [x + sx, y + sy]).collect();
    let [cx, cy] = out[0];
    let mut ring = 1;
    while out.len() < count {
        let around = 6 * ring;
        for i in 0..around {
            let angle = std::f32::consts::TAU * i as f32 / around as f32;
            let r = spacing * ring as f32;
            out.push([cx + r * angle.cos(), cy + r * angle.sin()]);
        }
        ring += 1;
    }
    out.truncate(count);
    out
}

/// Where each army is drawn.
fn army_spots(war: &WorldWar) -> Vec<(ArmyId, [f32; 2])> {
    let mut out = Vec::new();
    for place in 0..war.map.territories.len() {
        let here: Vec<&Army> = war.campaign.armies_in(place).collect();
        let spots = spots(war, place, here.len());
        out.extend(here.iter().zip(spots).map(|(a, s)| (a.id, s)));
    }
    out
}

/// Draws each territory's model, again where its owner has changed.
fn draw_territories(
    mut commands: Commands,
    war: Res<WorldWar>,
    mut models: ResMut<MapModels>,
    mut assets: MapAssets,
    drawn: Query<(Entity, &TerritoryModel)>,
) {
    if !war.is_changed() {
        return;
    }
    let owner = |p: Place| war.campaign.owners[war.campaign.rules.stands_for(p)];
    let mut fresh = vec![true; war.map.territories.len()];
    for (e, t) in &drawn {
        match t.owner == owner(t.place) {
            true => fresh[t.place] = false,
            false => commands.entity(e).despawn(),
        }
    }
    for (place, t) in war.map.territories.iter().enumerate() {
        let Some(template) = t.object.as_ref().filter(|_| fresh[place]) else {
            continue;
        };
        let paint = match t.kind {
            TerritoryKind::Normal | TerritoryKind::Alias => {
                Some(owner(place).map_or(UNOWNED, painted))
            }
            _ => None,
        };
        let thing = thing(template.as_str(), place as u32, t.location);
        let mut parts = assets.models();
        match models
            .0
            .spawn_object(&mut commands, &mut parts, &thing, paint)
        {
            Some(e) => {
                commands.entity(e).insert((
                    TerritoryModel {
                        place,
                        owner: owner(place),
                    },
                    DespawnOnExit(Screen::WorldMap),
                ));
            }
            None => debug!("World War II: {template} can't be drawn"),
        }
    }
}

/// An army as it's drawn: which, its template, its owner and where.
type Drawn = (ArmyId, Id, Side, [f32; 2]);

/// Draws the armies, all again whenever any has changed.
fn draw_armies(
    mut commands: Commands,
    war: Res<WorldWar>,
    mut models: ResMut<MapModels>,
    mut assets: MapAssets,
    drawn: Query<Entity, With<ArmyModel>>,
    mut last: Local<Option<Vec<Drawn>>>,
) {
    if last.is_some() && !war.is_changed() {
        return;
    }
    let spots = army_spots(&war);
    let now: Vec<Drawn> = (spots.iter())
        .filter_map(|&(id, at)| {
            let a = war.campaign.army(id)?;
            Some((id, a.kind.clone(), a.owner, at))
        })
        .collect();
    if last.as_ref() == Some(&now) && !drawn.is_empty() {
        return;
    }
    drawn.iter().for_each(|e| commands.entity(e).despawn());
    for (id, kind, owner, at) in &now {
        let thing = thing(kind.as_str(), *id, *at);
        let mut parts = assets.models();
        let spawned =
            (models.0).spawn_object(&mut commands, &mut parts, &thing, Some(painted(*owner)));
        if let Some(e) = spawned {
            commands
                .entity(e)
                .insert((ArmyModel, DespawnOnExit(Screen::WorldMap)));
        }
    }
    *last = Some(now);
}

/// Rings the selected army, with arrows to where it could go: green to
/// friendly territories, red to the rest.
fn mark_selection(war: Res<WorldWar>, selection: Res<Selection>, mut gizmos: Gizmos) {
    let at = |[x, y]: [f32; 2]| world(x, y, 0.3);
    match *selection {
        Selection::Army(id) => {
            let Some(army) = war.campaign.army(id) else {
                return;
            };
            let Some(&(_, spot)) = army_spots(&war).iter().find(|(a, _)| *a == id) else {
                return;
            };
            let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            gizmos.circle(Isometry3d::new(at(spot), flat), 0.8, Color::WHITE);
            let mine = army.owner == war.player() && war.campaign.turn == war.player();
            if !mine {
                return;
            }
            for to in war.campaign.reach(army) {
                let colour = match war.campaign.friendly(army.owner, to) {
                    true => Color::srgb(0.2, 0.9, 0.2),
                    false => Color::srgb(0.9, 0.2, 0.2),
                };
                gizmos.arrow(at(spot), at(war.map.territories[to].location), colour);
            }
        }
        Selection::Territory(place) => {
            let [[x0, y0], [x1, y1]] = war.map.territories[place].bounds;
            let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]];
            gizmos.linestrip(corners.map(at), Color::WHITE);
        }
        Selection::Nothing => {}
    }
}

/// The map point under the cursor.
fn pointed(
    windows: &Query<&Window, With<bevy::window::PrimaryWindow>>,
    cameras: &Query<(&Camera, &GlobalTransform), With<RtsCamera>>,
) -> Option<[f32; 2]> {
    let cursor = windows.single().ok()?.cursor_position()?;
    let (camera, transform) = cameras.single().ok()?;
    let ray = camera.viewport_to_world(transform, cursor).ok()?;
    let along = ray.intersect_plane(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
    let p = ray.get_point(along);
    Some([p.x, -p.z])
}

/// A left click selects the army or territory under the pointer, or with
/// one of the player's armies selected, orders it there; a right click
/// selects nothing.
#[allow(clippy::too_many_arguments)]
fn click(
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<RtsCamera>>,
    panels: Panels,
    regions: Option<Res<Regions>>,
    mut war: ResMut<WorldWar>,
    mut selection: ResMut<Selection>,
    data: Res<Data>,
) {
    if buttons.just_pressed(MouseButton::Right) && !panels.under_cursor() {
        *selection = Selection::Nothing;
        return;
    }
    if !buttons.just_pressed(MouseButton::Left) || panels.under_cursor() {
        return;
    }
    let Some(point) = pointed(&windows, &cameras) else {
        return;
    };
    let near = (army_spots(&war).into_iter())
        .map(|(id, [x, y])| (id, (x - point[0]).hypot(y - point[1])))
        .filter(|(_, d)| *d < 0.8)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let mine = |id| (war.campaign.army(id)).is_some_and(|a| a.owner == war.player());
    let place = match (near, *selection) {
        // Clicking another side's army with one of the player's selected
        // orders it there.
        (Some((id, _)), Selection::Army(own)) if mine(own) && !mine(id) => {
            war.campaign.army(id).map(|a| a.at)
        }
        (Some((id, _)), _) => {
            *selection = Selection::Army(id);
            return;
        }
        (None, _) => territory_at(&war, regions.as_deref(), point),
    };
    let Some(place) = place else {
        return;
    };
    let strings = data.0.strings();
    *selection = pick(&mut war, *selection, place, &strings);
}

/// What choosing `place` with `selected` selected does: orders the
/// player's army there, or else selects it.
pub(crate) fn pick(
    war: &mut WorldWar,
    selected: Selection,
    place: Place,
    strings: &tgdata::Strings,
) -> Selection {
    let player = war.player();
    if let Selection::Army(id) = selected
        && let Some(army) = war.campaign.army(id)
        && army.owner == player
        && army.at != war.campaign.rules.stands_for(place)
    {
        let _ = war.tell(strings, |c| c.command(player, id, place, None));
        return selected;
    }
    Selection::Territory(war.campaign.rules.stands_for(place))
}

/// How a side's name is coloured, as the player sees it.
fn relation(war: &WorldWar, side: Option<Side>) -> Color {
    let player = war.player();
    match side {
        Some(s) if s == player => Color::srgb(0.3, 0.9, 0.3),
        Some(s) if war.campaign.allies(s, player) => Color::srgb(0.4, 0.6, 1.0),
        Some(_) => Color::srgb(0.95, 0.3, 0.3),
        None => Color::srgb(0.6, 0.6, 0.6),
    }
}

#[derive(Component)]
struct BuyArmy(Id);

#[derive(Component)]
struct BuyTechnology(Id);

#[derive(Component)]
struct Upgrade(ArmyId, Option<Id>);

#[derive(Component)]
struct ArmyChoice(ArmyId);

fn spawn_interface(
    mut commands: Commands,
    war: Res<WorldWar>,
    selection: Res<Selection>,
    shop: Res<ShopOpen>,
    data: Res<Data>,
    shown: Query<Entity, With<Interface>>,
) {
    shown.iter().for_each(|e| commands.entity(e).despawn());
    let strings = data.0.strings();
    let said = crate::ui::said(&strings);
    let c = &war.campaign;
    let player = war.player();
    let turn = c.turn;
    let root = commands
        .spawn((
            Interface,
            DespawnOnExit(Screen::WorldMap),
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::all(px(8)),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let bar = |commands: &mut Commands, parent: Entity| {
        let node = Node {
            column_gap: px(24),
            padding: UiRect::axes(px(12), px(6)),
            align_items: AlignItems::Center,
            ..default()
        };
        (commands.spawn((ChildOf(parent), panel(Surface::Hud, node), Blocks))).id()
    };

    // Along the top: the date, whose turn, their money and income.
    let top = commands
        .spawn((
            ChildOf(root),
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Start,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let status = bar(&mut commands, top);
    commands.spawn((
        label(date_label(c.date()), Font::HudTitle, Ink::Body),
        called("worldwar.date"),
        ChildOf(status),
    ));
    commands.spawn((
        coloured(
            war.side_name(turn),
            Font::HudTitle,
            relation(&war, Some(turn)),
        ),
        ChildOf(status),
    ));
    let money = format!("{} (+{})", c.sides[turn].money, c.income(turn));
    commands.spawn((label(money, Font::HudTitle, Ink::Gain), ChildOf(status)));
    if turn != player {
        let playing = said("metagame_turn_status_label|s", "%s is playing their turn");
        let playing = playing.replacen("%s", war.side_name(turn), 1);
        commands.spawn((label(playing, Font::Hud, Ink::Help), ChildOf(status)));
    }
    // The log, top right.
    let log = commands
        .spawn((
            ChildOf(top),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                max_width: px(520),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let start = war.log.len().saturating_sub(LOG_LINES);
    for line in &war.log[start..] {
        let ink = match line.kind {
            LineKind::Error => Ink::Warn,
            _ => Ink::Body,
        };
        commands.spawn((
            panel(Surface::Popup, Node::default()),
            ChildOf(log),
            children![label(line.text.clone(), Font::Hud, ink)],
        ));
    }

    // Along the bottom: what's selected, the shop, and the buttons.
    let bottom = commands
        .spawn((
            ChildOf(root),
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::End,
                column_gap: px(8),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let card = |commands: &mut Commands| {
        let node = Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(10)),
            row_gap: px(4),
            min_width: px(280),
            ..default()
        };
        (commands.spawn((ChildOf(bottom), panel(Surface::Hud, node), Blocks))).id()
    };
    let info = card(&mut commands);
    selected(&mut commands, info, &war, *selection, &strings);
    if shop.0 && turn == player {
        let sold = card(&mut commands);
        shop_list(&mut commands, sold, &war);
    }
    let buttons = commands
        .spawn((
            ChildOf(bottom),
            panel(
                Surface::Hud,
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(10)),
                    row_gap: px(6),
                    ..default()
                },
            ),
            Blocks,
        ))
        .id();
    if c.winner.is_some() {
        let won = c.winner.is_some_and(|w| c.allies(w, player));
        let (words, ink) = match won {
            true => ("Victory", Ink::Gain),
            false => ("Defeat", Ink::Warn),
        };
        commands.spawn((label(words, Font::Heading, ink), ChildOf(buttons)));
    } else if let Some(place) = c.pending_battle() {
        let pending = format!("Battle pending in {}", war.territory_name(place));
        commands.spawn((label(pending, Font::Hud, Ink::Warn), ChildOf(buttons)));
    }
    if turn == player && c.winner.is_none() {
        commands.spawn_button(
            buttons,
            "Purchase",
            Font::Body,
            "worldwar.shop",
            toggle_shop,
        );
        commands.spawn_button(
            buttons,
            "End Turn",
            Font::Body,
            "worldwar.end-turn",
            end_turn,
        );
    }
    commands.spawn_button(buttons, "Exit", Font::Body, "worldwar.exit", ask_exit);
}

/// How many lines of the log show over the map.
const LOG_LINES: usize = 10;

/// What the selection panel says of what's selected.
fn selected(
    commands: &mut Commands,
    info: Entity,
    war: &WorldWar,
    selection: Selection,
    strings: &tgdata::Strings,
) {
    let said = crate::ui::said(strings);
    let c = &war.campaign;
    let line = |commands: &mut Commands, words: String, ink: Ink| {
        commands.spawn((label(words, Font::Hud, ink), ChildOf(info)));
    };
    match selection {
        Selection::Nothing => line(commands, "Select a territory or an army".into(), Ink::Help),
        Selection::Territory(place) => {
            let t = &c.rules.territories[place];
            commands.spawn((
                label(t.name.clone(), Font::HudTitle, Ink::Body),
                ChildOf(info),
            ));
            let owner = c.owners[place];
            let name = match owner {
                Some(o) => war.side_name(o).to_string(),
                None if t.kind == TerritoryKind::Neutral => {
                    said("metagame_object_display_neutral", "Neutral")
                }
                None => said("metagame_object_display_independent", "Independent"),
            };
            commands.spawn((
                coloured(name, Font::Hud, relation(war, owner)),
                ChildOf(info),
            ));
            line(commands, format!("Production {}", t.production), Ink::Body);
            for army in c.armies_in(place) {
                let mine = army.owner == war.player();
                let words = format!("{} ({})", c.army_type(army).name, war.side_name(army.owner));
                let mut button = commands.spawn((
                    crate::ui::button(words, Font::Hud),
                    called(format!("worldwar.army.{}", army.id)),
                    ArmyChoice(army.id),
                    ChildOf(info),
                ));
                button.observe(select_army);
                if !mine {
                    button.insert(Ink::Muted);
                }
            }
        }
        Selection::Army(id) => {
            let Some(army) = c.army(id) else {
                return line(commands, "Select a territory or an army".into(), Ink::Help);
            };
            let kind = c.army_type(army);
            commands.spawn((
                label(kind.name.clone(), Font::HudTitle, Ink::Body),
                ChildOf(info),
            ));
            commands.spawn((
                coloured(
                    war.side_name(army.owner),
                    Font::Hud,
                    relation(war, Some(army.owner)),
                ),
                ChildOf(info),
            ));
            line(commands, war.territory_name(army.at).to_string(), Ink::Body);
            line(
                commands,
                format!("Moves left {}", c.moves_left(army)),
                Ink::Body,
            );
            let divisions: Vec<&str> = (army.divisions.iter())
                .map(|d| {
                    c.rules
                        .divisions
                        .get(d)
                        .map_or(d.as_str(), |d| d.name.as_str())
                })
                .collect();
            if !divisions.is_empty() {
                line(commands, divisions.join(", "), Ink::Help);
            }
            let upgrades = c.upgrades(army);
            if army.owner != war.player() || c.turn != war.player() || upgrades.is_empty() {
                return;
            }
            for (division, cost) in upgrades {
                let name = (c.rules.divisions.get(&division))
                    .map_or(division.to_string(), |d| d.name.clone());
                commands
                    .spawn((
                        crate::ui::button(format!("+ {name} ({cost})"), Font::Hud),
                        called(format!("worldwar.upgrade.{division}")),
                        Upgrade(id, Some(division)),
                        ChildOf(info),
                    ))
                    .observe(upgrade);
            }
            commands
                .spawn((
                    crate::ui::button("Upgrade All", Font::Hud),
                    called("worldwar.upgrade-all"),
                    Upgrade(id, None),
                    ChildOf(info),
                ))
                .observe(upgrade);
        }
    }
}

/// The shop's armies and technologies, those the side has greyed.
fn shop_list(commands: &mut Commands, list: Entity, war: &WorldWar) {
    let c = &war.campaign;
    let side = c.turn;
    let shop = &c.rules.sides[side].shop;
    commands.spawn((label("Armies", Font::HudTitle, Ink::Body), ChildOf(list)));
    for (kind, cost) in &shop.armies {
        let name = c
            .rules
            .armies
            .get(kind)
            .map_or(kind.to_string(), |a| a.name.clone());
        commands
            .spawn((
                crate::ui::button(format!("{name} ({cost})"), Font::Hud),
                called(format!("worldwar.buy.{kind}")),
                BuyArmy(kind.clone()),
                ChildOf(list),
            ))
            .observe(buy_army);
    }
    commands.spawn((
        label("Technologies", Font::HudTitle, Ink::Body),
        ChildOf(list),
    ));
    let grid = commands
        .spawn((
            ChildOf(list),
            Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                column_gap: px(4),
                row_gap: px(2),
                ..default()
            },
        ))
        .id();
    for (technology, cost) in &shop.technologies {
        let name = super::technology_name(&war.technologies, technology);
        let words = format!("{name} ({cost})");
        if c.sides[side].technologies.contains(technology) {
            commands.spawn((disabled(words, Font::Small), ChildOf(grid)));
            continue;
        }
        commands
            .spawn((
                crate::ui::button(words, Font::Small),
                called(format!("worldwar.tech.{technology}")),
                BuyTechnology(technology.clone()),
                ChildOf(grid),
            ))
            .observe(buy_technology);
    }
}

fn select_army(
    activate: On<Activate>,
    choices: Query<&ArmyChoice>,
    mut selection: ResMut<Selection>,
) {
    if let Ok(ArmyChoice(id)) = choices.get(activate.entity) {
        *selection = Selection::Army(*id);
    }
}

fn toggle_shop(_: On<Activate>, mut shop: ResMut<ShopOpen>) {
    shop.0 = !shop.0;
}

fn end_turn(_: On<Activate>, mut war: ResMut<WorldWar>, data: Res<Data>) {
    let player = war.player();
    let _ = war.tell(&data.0.strings(), |c| c.end_turn(player));
}

/// Asks before buying, as Purchase Confirmation has it, then buys.
fn confirm_purchase(
    commands: &mut Commands,
    words: &confirm::Words,
    strings: &tgdata::Strings,
    name: &str,
    buy: impl Fn(&mut WorldWar, &tgdata::Strings) + Send + Sync + 'static,
) {
    let question = strings.or("metagame_confirm_purchase|s", "Purchase %s?");
    let question = question.replacen("%s", name, 1);
    let ok = move |_: On<Activate>, mut war: ResMut<WorldWar>, data: Res<Data>| {
        buy(&mut war, &data.0.strings());
    };
    confirm::confirm(commands, words, Screen::WorldMap, question, ok);
}

fn buy_army(
    activate: On<Activate>,
    mut commands: Commands,
    items: Query<&BuyArmy>,
    war: Res<WorldWar>,
    words: Res<confirm::Words>,
    data: Res<Data>,
) {
    let Ok(BuyArmy(kind)) = items.get(activate.entity) else {
        return;
    };
    let name = war
        .campaign
        .rules
        .armies
        .get(kind)
        .map_or(kind.to_string(), |a| a.name.clone());
    let kind = kind.clone();
    confirm_purchase(
        &mut commands,
        &words,
        &data.0.strings(),
        &name,
        move |war, strings| {
            let player = war.player();
            let _ = war.tell(strings, |c| c.buy_army(player, &kind));
        },
    );
}

fn buy_technology(
    activate: On<Activate>,
    mut commands: Commands,
    items: Query<&BuyTechnology>,
    war: Res<WorldWar>,
    words: Res<confirm::Words>,
    data: Res<Data>,
) {
    let Ok(BuyTechnology(technology)) = items.get(activate.entity) else {
        return;
    };
    let name = super::technology_name(&war.technologies, technology);
    let technology = technology.clone();
    confirm_purchase(
        &mut commands,
        &words,
        &data.0.strings(),
        &name,
        move |war, strings| {
            let player = war.player();
            let _ = war.tell(strings, |c| c.buy_technology(player, &technology));
        },
    );
}

fn upgrade(
    activate: On<Activate>,
    items: Query<&Upgrade>,
    mut war: ResMut<WorldWar>,
    data: Res<Data>,
) {
    let Ok(Upgrade(id, division)) = items.get(activate.entity) else {
        return;
    };
    let player = war.player();
    let strings = data.0.strings();
    let _ = war.tell(&strings, |c| match division {
        Some(d) => c.upgrade(player, *id, d),
        None => c.upgrade_all(player, *id),
    });
}

fn ask_exit(_: On<Activate>, mut commands: Commands, words: Res<confirm::Words>, data: Res<Data>) {
    let question = data
        .0
        .strings()
        .or("metagame_end_game_confirm", "Exit World War II?");
    let ok = |_: On<Activate>, mut next: ResMut<NextState<Screen>>| next.set(Screen::WorldWar);
    confirm::confirm(&mut commands, &words, Screen::WorldMap, question, ok);
}
