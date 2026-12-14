//! What's drawn on the map over what's selected or focused: rings,
//! the selection box and health bars, in each side's tint.

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use tgdata::{Footing, Shape};
use tgrender::MapObject;
use tgrender::camera::RtsCamera;
use tgrender::decals::DecalMaterial;
use tgrender::models::{Footprint, GroundSize};
use tgrender::overlay::{self, BUILDING_HEALTH_BAR, HEALTH_BAR, Mark, OverlayImages, SQUARE_INSET};
use tgrender::space::world;
use tgsim::{Moved, Relation, World};

use crate::ui_scale::{OnMap, overlaps_view, place_on_map, within_view};
use crate::views::{BuildingView, UnitView, Viewed};
use crate::{Focus, Loaded, Local, Screen, Selection, Sim, ui};

/// The flat square marks are drawn on and their materials, one per
/// [`TINTS`].
#[derive(Resource)]
pub(crate) struct Marks {
    /// How units' marks are sized to them.
    ovals: tgdata::OvalMarks,
    square: Handle<Mesh>,
    rings: [Handle<DecalMaterial>; 3],
    squares: [Handle<DecalMaterial>; 3],
}

/// The box drawn while dragging to select organizations.
#[derive(Component)]
pub(crate) struct SelectionBox;

/// The square under a focused building, draped over the ground in a mesh of
/// its own: which building and how big.
#[derive(Component)]
pub(crate) struct DrapedMark(pub(crate) usize, pub(crate) Vec2);

/// The things flashing as targets, each with when it began on the real
/// clock, and how many of the sim's scripted shows have been looked at.
#[derive(Resource)]
pub(crate) struct Flashes {
    look: tgdata::TargetFlash,
    things: Vec<(Flashed, f32)>,
    seen: usize,
}

/// What flashes: an organization's banner, or a unit's or building's mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Flashed {
    Organization(usize),
    Unit(usize),
    Building(usize),
}

impl Flashes {
    fn new(look: tgdata::TargetFlash) -> Self {
        Flashes {
            look,
            things: Vec::new(),
            seen: 0,
        }
    }

    /// Starts `thing` flashing at `now`, again if it already was.
    fn start(&mut self, thing: Flashed, now: f32) {
        self.things.retain(|(t, _)| *t != thing);
        self.things.push((thing, now));
    }

    /// Ends the flashes run out at `now`, but for those still focused,
    /// which blink on the same beat until they aren't.
    fn end(&mut self, now: f32, focused: impl Fn(Flashed) -> bool) {
        let length = self.look.toggle * self.look.toggles as f32;
        self.things
            .retain(|&(t, began)| now - began < length || focused(t));
    }

    /// Whether `thing`'s mark shows at `now`: on the flash's beat while
    /// it flashes, otherwise while it's `focused`.
    pub(crate) fn marked(&self, thing: Flashed, focused: bool, now: f32) -> bool {
        match self.things.iter().find(|(t, _)| *t == thing) {
            Some(&(_, began)) => (((now - began) / self.look.toggle) as u64).is_multiple_of(2),
            None => focused,
        }
    }

    fn flashing(&self) -> impl Iterator<Item = Flashed> + '_ {
        self.things.iter().map(|&(t, _)| t)
    }
}

/// Starts what triggers flash, and ends flashes that have run out.
pub(crate) fn flash(
    sim: Res<Sim>,
    focus: Res<Focus>,
    time: Res<Time<Real>>,
    mut flashes: ResMut<Flashes>,
    orders: Option<ResMut<crate::orders::Orders>>,
) {
    let now = time.elapsed_secs();
    // What an order's aimed at flashes once it's asked for.
    for aimed in orders.map(|mut o| o.take_aimed()).unwrap_or_default() {
        for thing in aimed_things(&sim.0, aimed) {
            flashes.start(thing, now);
        }
    }
    let shown = &sim.0.triggers.shown;
    for s in shown.get(flashes.seen..).unwrap_or_default() {
        if let tgsim::Scripted::Flash {
            organization,
            things,
        } = &s.scripted
        {
            let things = things.iter().map(|t| match *t {
                tgsim::Target::Unit(u) => Flashed::Unit(u),
                tgsim::Target::Building(b) => Flashed::Building(b),
            });
            for thing in organization
                .map(Flashed::Organization)
                .into_iter()
                .chain(things)
            {
                flashes.start(thing, now);
            }
        }
    }
    flashes.seen = shown.len();
    flashes.end(now, |thing| focuses(&sim.0, *focus, thing));
}

/// What flashes for an order aimed at `aimed`: a regiment's banner with
/// its units, or the one thing.
fn aimed_things(sim: &World, aimed: tgsim::Shelled) -> Vec<Flashed> {
    match aimed {
        tgsim::Shelled::Thing(tgsim::Piece::Organization(r)) if r < sim.organizations.len() => {
            let units = sim.survivors(r).map(Flashed::Unit);
            std::iter::once(Flashed::Organization(r))
                .chain(units)
                .collect()
        }
        tgsim::Shelled::Thing(tgsim::Piece::Building(b)) => vec![Flashed::Building(b)],
        tgsim::Shelled::Unit(u) => vec![Flashed::Unit(u)],
        _ => Vec::new(),
    }
}

/// Whether `focus` is on `thing`, a unit counting as its organization.
fn focuses(sim: &World, focus: Focus, thing: Flashed) -> bool {
    match thing {
        Flashed::Organization(r) => focus == Focus::Organization(r),
        Flashed::Unit(u) => focus == Focus::Organization(sim.units[u].organization),
        Flashed::Building(b) => focus == Focus::Building(b),
    }
}

/// One of the health bars drawn over the screen.
#[derive(Component)]
pub(crate) struct HealthBar;

/// Loads what [`show_focus`] and [`show_health`] draw with, and the box
/// [`select`] draws.
pub(crate) fn setup_overlays(
    mut commands: Commands,
    loaded: Res<Loaded>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DecalMaterial>>,
    mut images: ResMut<Assets<Image>>,
    formats: Res<CompressedImageFormatSupport>,
) {
    let images = OverlayImages::load(&loaded.game, &mut images, formats.0);
    let mut tinted = |image: &Option<Handle<Image>>| {
        TINTS.map(|c| materials.add(overlay::ground_mark_material(image.clone(), c)))
    };
    commands.insert_resource(Marks {
        ovals: loaded.game.oval_marks(),
        square: meshes.add(overlay::flat_square()),
        rings: tinted(&images.ring),
        squares: tinted(&images.square),
    });
    commands.insert_resource(images);
    commands.insert_resource(Flashes::new(loaded.game.target_flash()));
    commands.spawn((
        SelectionBox,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(px(1)),
            ..default()
        },
        BorderColor::all(OWN),
        BackgroundColor(OWN.with_alpha(0.1)),
        Visibility::Hidden,
        GlobalZIndex(ui::layer::SELECTING),
        Pickable::IGNORE,
        DespawnOnExit(Screen::Match),
    ));
}

pub(crate) const OWN: Color = Color::srgb(0.1, 0.9, 0.1);
const FRIEND: Color = Color::srgb(0.2, 0.55, 1.0);
const OTHER: Color = Color::srgb(0.95, 0.15, 0.1);
/// What marks things by how their owner stands toward the player, by
/// [`tint`].
pub(crate) const TINTS: [Color; 3] = [OWN, FRIEND, OTHER];

/// Which of [`Marks`]' tints suits what `owner` owns.
pub(crate) fn tint(sim: &World, local: Option<u32>, owner: u32) -> usize {
    match local.map(|p| sim.sides.relation(p, owner)) {
        Some(Relation::Itself) => 0,
        Some(Relation::Ally) => 1,
        _ => 2,
    }
}

type ShownMark = (
    &'static mut Transform,
    &'static mut MeshMaterial3d<DecalMaterial>,
    &'static mut Visibility,
);

/// How wide the ring round a flare under the cursor is, about its rings'.
const FLARE_RING: f32 = 3.0;

/// Rings the units of the organization under the cursor, and the flare
/// under it or selected, and squares the building under it, each mark sized to the model's footprint.
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_focus(
    mut commands: Commands,
    focus: Res<Focus>,
    selection: Res<Selection>,
    sim: Res<Sim>,
    loaded: Res<Loaded>,
    local: Res<Local>,
    marks: Res<Marks>,
    (fixed, real): (Res<Time<Fixed>>, Res<Time<Real>>),
    (flashes, fog): (Res<Flashes>, Res<crate::fog::Fog>),
    units: Query<(&UnitView, Option<&GroundSize>)>,
    viewed: Res<Viewed>,
    buildings: Query<(&BuildingView, &MapObject, Option<&Footprint>)>,
    mut shown: Query<ShownMark, (With<Mark>, Without<DrapedMark>)>,
    mut draped: Query<(Entity, &DrapedMark, &mut MeshMaterial3d<DecalMaterial>)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    // The ring fills its image but for a thin margin.
    const RING_FILL: f32 = 238.0 / 256.0;
    // The size the units' mark textures are given across
    // (`VFXProjectedTextureOval`'s `texture_size`).
    const OVAL_TEXTURE: f32 = 2.0;
    let ground = &loaded.map.ground;
    let t = fixed.overstep_fraction();
    let now = real.elapsed_secs();
    let mut wanted = Vec::new();
    let mut squares = Vec::new();
    // Nothing's focused in a scripted scene (`pointing::unfocus`).
    let focus = *focus;
    // A flare is ringed while it's selected, and while it's pointed at.
    let flares = [selection.flare().filter(|_| !sim.0.triggers.cutscene)]
        .into_iter()
        .chain([match focus {
            Focus::Flare(id) => Some(id),
            _ => None,
        }]);
    for id in flares.flatten() {
        if let Some(flare) = sim.0.flare(id) {
            let material = &marks.rings[tint(&sim.0, local.0, flare.owner)];
            let at = sim.0.flare_position(flare);
            let size = Vec2::splat(FLARE_RING) / RING_FILL;
            let transform = overlay::mark_transform(ground, Footing::Ground, at, [0.0, 1.0], size);
            wanted.push((transform, material.clone()));
        }
    }
    // What's focused, and what flashes where the player can see it, each
    // marked on the flash's beat while it flashes.
    let cutscene = sim.0.triggers.cutscene;
    let flashed = flashes.flashing().filter(|_| !cutscene);
    let mut ringed: Vec<usize> = Vec::new();
    let mut boxed: Vec<usize> = Vec::new();
    match focus {
        Focus::Organization(r) => ringed.extend(&sim.0.organizations[r].units),
        Focus::Building(b) => boxed.push(b),
        Focus::Nothing | Focus::Flare(_) => {}
    }
    for thing in flashed {
        match thing {
            Flashed::Unit(u) if fog.shows_unit(u) && !ringed.contains(&u) => ringed.push(u),
            Flashed::Building(b)
                if fog.building(b) != crate::fog::Look::Hidden && !boxed.contains(&b) =>
            {
                boxed.push(b)
            }
            _ => {}
        }
    }
    for (view, ground_size) in &units {
        let u = view.unit;
        let unit = &sim.0.units[u];
        if !ringed.contains(&u) || !unit.alive() {
            continue;
        }
        let focused = focus == Focus::Organization(unit.organization);
        if !flashes.marked(Flashed::Unit(u), focused, now) {
            continue;
        }
        let owner = sim.0.organizations[unit.organization].owner;
        let material = &marks.rings[tint(&sim.0, local.0, owner)];
        let at = unit.drawn_at(t);
        let reach = ground_size.map_or([0.0; 2], |g| g.0.to_array());
        let size = Vec2::from(marks.ovals.size(reach, OVAL_TEXTURE));
        // On the land's height even under a ship, where the water covers it.
        let transform = overlay::mark_transform(ground, Footing::Ground, at, unit.facing, size);
        wanted.push((transform, material.clone()));
    }
    for b in boxed {
        let focused = focus == Focus::Building(b);
        if !flashes.marked(Flashed::Building(b), focused, now) {
            continue;
        }
        let building = &sim.0.buildings[b];
        let material = &marks.squares[tint(&sim.0, local.0, building.owner)];
        let view = viewed.building(b).and_then(|e| buildings.get(e).ok());
        if let Some((_, object, footprint)) = view {
            let [fx, fy, _] = object.0.head.facing;
            let size = claimed_size(building, footprint) / (1.0 - 2.0 * SQUARE_INSET);
            squares.push((b, size, [fx, fy], material.clone()));
        }
    }
    // Each square keeps its mesh while its building and size stay.
    let mut kept = vec![false; squares.len()];
    for (entity, mark, mut material) in &mut draped {
        let same = |(i, (b, size, ..)): &(usize, &(usize, Vec2, [f32; 2], _))| {
            !kept[*i] && mark.0 == *b && mark.1 == *size
        };
        match squares.iter().enumerate().find(same).map(|(i, _)| i) {
            Some(i) => {
                let m = &squares[i].3;
                if material.0 != *m {
                    material.0 = m.clone();
                }
                kept[i] = true;
            }
            None => commands.entity(entity).despawn(),
        }
    }
    let missing = squares.into_iter().zip(kept).filter(|(_, kept)| !kept);
    for ((b, size, facing, material), _) in missing {
        let mesh = overlay::draped_square(ground, sim.0.buildings[b].position, facing, size);
        commands.spawn((
            Mark,
            DrapedMark(b, size),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            DespawnOnExit(Screen::Match),
        ));
    }
    let mut wanted = wanted.into_iter();
    for (mut transform, mut material, mut visibility) in &mut shown {
        match wanted.next() {
            Some((t, m)) => {
                *transform = t;
                if material.0 != m {
                    material.0 = m;
                }
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for (transform, material) in wanted {
        commands.spawn((
            Mark,
            Mesh3d(marks.square.clone()),
            MeshMaterial3d(material),
            transform,
            DespawnOnExit(Screen::Match),
        ));
    }
}

/// The ground a building's template claims, which takes in its pad and
/// yard; the model's own box is about its walls.
fn claimed_size(building: &tgsim::Building, footprint: Option<&Footprint>) -> Vec2 {
    let claimed = match building.obstacle.as_ref().map(|o| o.shape) {
        Some(Shape::Rect { width, height }) => Some(Vec2::new(width, height)),
        Some(Shape::Circle { radius }) => Some(Vec2::splat(2.0 * radius)),
        _ => None,
    };
    claimed
        .or(footprint.map(|f| f.0))
        .unwrap_or(Vec2::splat(4.0))
}

/// How far below its thing's position a bar's middle hangs: the larger
/// of its look's half-sizes over the ground, as its rings are sized from.
fn bar_drop(ground_size: Option<&GroundSize>) -> f32 {
    ground_size.map_or(0.0, |g| g.0.max_element() / 2.0)
}

/// Draws a health bar for each unit of the selected organizations and the
/// one under the cursor, and for the selected building and the one under
/// the cursor, whoever's they are: at the point [`bar_drop`] puts it, the
/// width a bar has there but square to the screen and over everything.
/// See [object display](../../../docs/spec/object-display.toml#health-bar-placement).
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_health(
    mut commands: Commands,
    (selection, focus): (Res<Selection>, Res<Focus>),
    sim: Res<Sim>,
    loaded: Res<Loaded>,
    images: Res<OverlayImages>,
    fixed: Res<Time<Fixed>>,
    ui: Res<UiScale>,
    cameras: Query<(&Camera, &Transform), With<RtsCamera>>,
    units: Query<(&UnitView, Option<&GroundSize>)>,
    buildings: Query<(&BuildingView, Option<&GroundSize>)>,
    mut bars: Query<(&mut Node, &mut ImageNode, &mut Visibility), With<HealthBar>>,
) {
    let mut wanted = Vec::new();
    // A scripted scene shows no bars.
    let camera = cameras.single().ok().filter(|_| !sim.0.triggers.cutscene);
    if let Some((camera, transform)) = camera {
        // This frame's camera, which moves after transforms propagate.
        let global = GlobalTransform::from(*transform);
        let ground = &loaded.map.ground;
        let t = fixed.overstep_fraction();
        // Where each bar's middle goes, its size there, the frame it shows
        // and how many bars it's below that point.
        let mut shown = Vec::new();
        let organization_shown =
            |r: usize| selection.organizations().contains(&r) || *focus == Focus::Organization(r);
        let building_shown =
            |b: usize| selection.building() == Some(b) || *focus == Focus::Building(b);
        for (view, ground_size) in &units {
            let unit = &sim.0.units[view.unit];
            if !organization_shown(unit.organization) || !unit.alive() {
                continue;
            }
            if unit.fighter.is_none() {
                continue;
            }
            let [x, y] = unit.drawn_at(t);
            let stands = ground.stand_at(view.footing, [x, y]);
            let at = world(x, y, stands - bar_drop(ground_size));
            let image = images.health_bar(unit.health / sim.0.max_health(view.unit));
            shown.push((at, HEALTH_BAR, image, 0.0));
        }
        for (view, ground_size) in &buildings {
            let b = view.building;
            let building = &sim.0.buildings[b];
            // A disabled one shows its empty bar.
            if !building_shown(b) || building.gone() {
                continue;
            }
            let [x, y] = building.position;
            let at = world(x, y, view.placed.y - bar_drop(ground_size));
            let image = images.building_health_bar(building.health / building.max_health());
            shown.push((at, BUILDING_HEALTH_BAR, image, 0.0));
            // A relay's supply stockpile, from the same point but drawn
            // just under its health.
            if let Some(supply) = sim
                .0
                .supply_of(b)
                .filter(|s| s.relay && s.stockpile_max > 0.0)
            {
                let share = building.supply.stockpile / supply.stockpile_max;
                let image = images.stockpile_bar(share);
                shown.push((at, BUILDING_HEALTH_BAR, image, 1.0));
            }
        }
        let half = transform.right().as_vec3() / 2.0;
        for (at, size, image, below) in shown {
            let Some(image) = image else {
                continue;
            };
            let (Ok(a), Ok(b)) = (
                camera.world_to_viewport(&global, at - half * size.x),
                camera.world_to_viewport(&global, at + half * size.x),
            ) else {
                continue;
            };
            let width = a.distance(b);
            let height = width * size.y / size.x;
            let centre = (a + b) / 2.0 + Vec2::new(0.0, height * 1.5 * below);
            let rect = Rect::from_center_size(centre, Vec2::new(width, height));
            if !overlaps_view(camera, rect) {
                continue;
            }
            wanted.push((within_view(camera, rect), image.clone()));
        }
    }
    let place = |node: &mut Node, r: Rect| place_on_map(node, r.min, r.size(), &ui);
    let mut wanted = wanted.into_iter();
    for (mut node, mut image, mut visibility) in &mut bars {
        match wanted.next() {
            Some((rect, frame)) => {
                place(&mut node, rect);
                if image.image != frame {
                    image.image = frame;
                }
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for (rect, frame) in wanted {
        let mut node = Node {
            position_type: PositionType::Absolute,
            ..default()
        };
        place(&mut node, rect);
        commands.spawn((
            HealthBar,
            node,
            OnMap,
            GlobalZIndex(ui::layer::HEALTH_BARS),
            ImageNode::new(frame).with_mode(NodeImageMode::Stretch),
            Pickable::IGNORE,
            DespawnOnExit(Screen::Match),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flashes() -> Flashes {
        Flashes::new(tgdata::TargetFlash {
            toggle: 0.25,
            toggles: 8,
        })
    }

    #[test]
    fn a_bar_hangs_by_the_larger_half_size() {
        // The USA battleship's marks: 2 × 1.32 across, 2 × 7.79 along.
        let ship = GroundSize(Vec2::new(2.64, 15.58));
        assert!((bar_drop(Some(&ship)) - 7.79).abs() < 1e-5);
        let wide = GroundSize(Vec2::new(6.0, 4.0));
        assert_eq!(bar_drop(Some(&wide)), 3.0);
        assert_eq!(bar_drop(None), 0.0);
    }

    #[test]
    fn a_flash_blinks_four_times_over_two_seconds_then_ends() {
        let mut f = flashes();
        let unit = Flashed::Unit(3);
        f.start(unit, 10.0);
        let beat: Vec<bool> = (0..8)
            .map(|i| f.marked(unit, false, 10.1 + 0.25 * i as f32))
            .collect();
        assert_eq!(beat, [true, false, true, false, true, false, true, false]);
        f.end(11.9, |_| false);
        assert!(f.marked(unit, false, 11.6));
        f.end(12.0, |_| false);
        assert!(!f.marked(unit, false, 12.1));
        // A focused thing that isn't flashing keeps its mark.
        assert!(f.marked(unit, true, 12.1));
    }

    #[test]
    fn a_new_flash_starts_again_and_a_focused_one_blinks_on_until_it_goes() {
        let mut f = flashes();
        let building = Flashed::Building(1);
        f.start(building, 0.0);
        f.start(building, 1.9);
        f.end(3.0, |_| false);
        assert!(f.marked(building, false, 3.0), "on its new beat");
        assert!(
            !f.marked(building, true, 3.2),
            "off on the beat though focused"
        );
        f.end(9.0, |t| t == building);
        // 7.1 s in, the 29th half-period: on.
        assert!(f.marked(building, true, 9.0));
        f.end(9.5, |_| false);
        assert!(!f.marked(building, false, 9.5));
    }

    #[test]
    fn an_aimed_at_regiment_flashes_its_banner_and_its_living_units() {
        let mut sim = crate::orders::testing::fresh();
        let unit = sim.organizations[0].units[0];
        let aimed = tgsim::Shelled::Thing(tgsim::Piece::Organization(0));
        let both = [Flashed::Organization(0), Flashed::Unit(unit)];
        assert_eq!(aimed_things(&sim, aimed), both);
        sim.units[unit].died = Some(1.0);
        assert_eq!(aimed_things(&sim, aimed), [Flashed::Organization(0)]);
        let building = tgsim::Shelled::Thing(tgsim::Piece::Building(5));
        assert_eq!(aimed_things(&sim, building), [Flashed::Building(5)]);
        let ground = tgsim::Shelled::Place([0.0, 0.0]);
        assert!(aimed_things(&sim, ground).is_empty());
    }
}
