//! The aircraft bringing organizations in, flying over the map or diving
//! to the ground shot down, and what they've dropped coming down under
//! its parachute; and the aircraft airfields send out.

use std::collections::HashMap;

use bevy::prelude::*;
use tgck::map::Thing;
use tgdata::Footing;
use tgrender::models::{ModelAssets, Models, pose};
use tgrender::{MapAssets, Playing};
use tgsim::{Descent, Moved, Seen, Stage, TICK};

use crate::views::thing_at;
use crate::{Drawn, Loaded, Local, Screen, Sim, fog};

/// What's drawn of the sim's deliveries: each one's aircraft, by its
/// index, and the falling model of each unit coming down, by its index.
#[derive(Resource, Default)]
pub struct Flights {
    /// `None` for one with no model to draw.
    planes: HashMap<usize, Option<Entity>>,
    falling: HashMap<usize, Option<Entity>>,
    /// The falling model of each unit killed in the air, by its index,
    /// which it lies on the ground as once down, with how far it sinks.
    fallen: HashMap<usize, (Entity, f32)>,
    /// The falling model of each building coming down, by its index.
    crates: HashMap<usize, Option<Entity>>,
    /// Each airfield's plane out, by its sortie's index.
    sorties: HashMap<usize, Option<Entity>>,
    /// The scale each of those is drawn at in full.
    full_size: HashMap<Entity, Vec3>,
    /// How many of the sim's deliveries, from the first, are over: gone,
    /// with all they brought on the ground.
    over: usize,
}

impl Flights {
    /// Whether the unit at `u`, killed in the air, is drawn on the model
    /// it fell on rather than its own.
    pub(crate) fn lies_fallen(&self, u: usize) -> bool {
        self.fallen.contains_key(&u) || matches!(self.falling.get(&u), Some(Some(_)))
    }

    /// The model the unit at `u` is drawn as instead of its own, if it's
    /// one: the aircraft it flies as, or what it falls or lies fallen on.
    pub(crate) fn model_of(&self, sim: &tgsim::World, u: usize) -> Option<Entity> {
        let planes = |by: &HashMap<usize, Option<Entity>>, of: &dyn Fn(usize) -> bool| {
            by.iter().find(|&(&i, _)| of(i)).and_then(|(_, e)| *e)
        };
        let flying = |d: usize| sim.deliveries.get(d).is_some_and(|d| d.plane == Some(u));
        let sortie = |s: usize| sim.sorties.get(s).is_some_and(|s| s.plane == Some(u));
        (self.falling.get(&u).copied().flatten())
            .or_else(|| self.fallen.get(&u).map(|&(e, _)| e))
            .or_else(|| planes(&self.planes, &flying))
            .or_else(|| planes(&self.sorties, &sortie))
    }
}

/// Draws each aircraft where it flies, until it leaves the map, and each
/// unit it's dropped where it's fallen to, until it lands.
#[allow(clippy::too_many_arguments)]
pub fn show(
    mut commands: Commands,
    sim: Res<Sim>,
    loaded: Res<Loaded>,
    local: Res<Local>,
    fog: Res<fog::Fog>,
    fixed: Res<Time<Fixed>>,
    mut drawn: ResMut<Drawn>,
    mut assets: MapAssets,
    mut flights: ResMut<Flights>,
    mut placed: Query<(&mut Transform, &mut Visibility)>,
    mut playing: Query<&mut Playing>,
    time: Res<Time>,
    mut sounds: ResMut<crate::sound::Sounds>,
) {
    let map = &loaded.map;
    let ground = &map.ground;
    let t = fixed.overstep_fraction();
    let flights = &mut *flights;
    // A side sees its own and its allies' wherever they are.
    let friends = local.0.map(|p| sim.0.sharing_sight(p));
    let seen = |owner: u32, at: [f32; 2]| {
        let ours = friends.as_ref().is_none_or(|f| f.contains(&owner));
        crate::ui::visible(ours || fog.at(at) == Seen::Visible)
    };
    let full_size = &mut flights.full_size;
    // The falling models of the dead, by the unit each is.
    let mut dying: Vec<(Entity, usize)> = Vec::new();
    // `size` is of the size it was first drawn at.
    let mut place = |e: Entity, at: Vec3, turned: Quat, shown: Visibility, size: f32| {
        if let Ok((mut transform, mut visibility)) = placed.get_mut(e) {
            (transform.translation, transform.rotation) = (at, turned);
            visibility.set_if_neq(shown);
            if size != 1.0 || full_size.contains_key(&e) {
                let full = *full_size.entry(e).or_insert(transform.scale);
                transform.scale = full * size;
            }
        }
    };
    let stands = |id, template: &str, at, facing| {
        thing_at(ground, Footing::Ground, id, template, at, facing)
    };
    let done = |d: &tgsim::Delivery| {
        (d.left.is_some() || d.down.is_some())
            && d.organization()
                .is_none_or(|r| !sim.0.organizations[r].arriving)
            && d.building()
                .is_none_or(|b| sim.0.buildings[b].descent.is_none())
    };
    for (d, delivery) in sim.0.deliveries.iter().enumerate().skip(flights.over) {
        let level = cruising_height(ground, delivery);
        // Down, its unit's remains are drawn instead.
        if delivery.left.is_some() || delivery.down.is_some() {
            take_down(&mut commands, &mut flights.planes, d);
        } else {
            let at = delivery.drawn_at(t);
            if !flights.planes.contains_key(&d) {
                let [x, y] = at;
                let heard = crate::sound::Spot::At([x, y, level]);
                sounds.cue(
                    &time,
                    delivery.template.as_str(),
                    |a| &a.created,
                    heard,
                    delivery.owner,
                );
            }
            let plane = *flights.planes.entry(d).or_insert_with(|| {
                let thing = stands(delivery.id, delivery.template.as_str(), at, delivery.facing);
                spawn_model(
                    &mut commands,
                    &mut drawn.0,
                    &mut assets,
                    &thing,
                    |m, c, a, t| m.spawn_unit(c, a, t, delivery.owner, 0.0),
                )
            });
            let (mut over, turned) = pose(ground, at, delivery.facing, None, Footing::Ground);
            over.y = level;
            let turned = nose_down(delivery.facing, delivery.dive()) * turned;
            if let Some(e) = plane {
                place(e, over, turned, seen(delivery.owner, at), 1.0);
            }
        }
        if let Some(b) = delivery.building() {
            let building = &sim.0.buildings[b];
            // Destroyed or not, it comes down.
            let Some(descent) = building.descent else {
                take_down(&mut commands, &mut flights.crates, b);
                continue;
            };
            let at = descent.over(t);
            let falling = *flights.crates.entry(b).or_insert_with(|| {
                let thing = stands(building.id, building.template.as_str(), at, building.facing);
                spawn_model(
                    &mut commands,
                    &mut drawn.0,
                    &mut assets,
                    &thing,
                    |m, c, a, t| m.spawn_falling(c, a, t, delivery.owner),
                )
            });
            let (mut over, turned) = pose(ground, at, building.facing, None, Footing::Ground);
            over.y = falling_height(ground, &descent, level - delivery.height, t);
            if let Some(e) = falling {
                place(e, over, turned, seen(delivery.owner, at), 1.0);
            }
        }
        let Some(r) = delivery.organization() else {
            continue;
        };
        for &u in &sim.0.organizations[r].units {
            let unit = &sim.0.units[u];
            let Some(descent) = unit.descent else {
                // Killed in the air, he lies on the model he fell on.
                let kept = (unit.landed.is_some())
                    .then(|| flights.falling.remove(&u).flatten())
                    .flatten();
                match kept {
                    Some(e) => {
                        let thing =
                            stands(unit.id, unit.template.as_str(), unit.position, unit.facing);
                        let depth = drawn.0.remains_depth(&thing, false);
                        flights.fallen.insert(u, (e, depth));
                    }
                    None => _ = take_down(&mut commands, &mut flights.falling, u),
                }
                continue;
            };
            let at = unit.drawn_at(t);
            let falling = *flights.falling.entry(u).or_insert_with(|| {
                let thing = stands(unit.id, unit.template.as_str(), at, unit.facing);
                spawn_model(
                    &mut commands,
                    &mut drawn.0,
                    &mut assets,
                    &thing,
                    |m, c, a, t| m.spawn_falling(c, a, t, delivery.owner),
                )
            });
            let (mut over, turned) = pose(ground, at, unit.facing, None, Footing::Ground);
            over.y = falling_height(ground, &descent, level - delivery.height, t);
            if let Some(e) = falling {
                place(e, over, turned, seen(delivery.owner, at), 1.0);
                if unit.died.is_some() {
                    dying.push((e, u));
                }
            }
        }
    }
    let mut gone = Vec::new();
    for (&u, &(e, depth)) in &flights.fallen {
        let unit = &sim.0.units[u];
        let remains = sim.0.unit_remains(u);
        let Some(sunk) = remains.and_then(|r| crate::views::sunk(r, sim.0.ticks, t)) else {
            gone.push(u);
            continue;
        };
        let at = unit.drawn_at(t);
        let (mut over, turned) = pose(ground, at, unit.facing, None, Footing::Ground);
        over.y -= depth * sunk;
        let owner = sim.0.organizations[unit.organization].owner;
        place(e, over, turned, seen(owner, at), 1.0);
        dying.push((e, u));
    }
    for u in gone {
        if let Some((e, _)) = flights.fallen.remove(&u) {
            commands.entity(e).despawn();
        }
    }
    // The death of one killed in the air plays on the model he falls on,
    // from when he died, and holds its last pose.
    for (e, u) in dying {
        let unit = &sim.0.units[u];
        if let Ok(mut p) = playing.get_mut(e) {
            p.set_look(sim.0.stance_look(u).map(|l| l.as_str()));
            let into = sim.0.ticks.saturating_sub(unit.died.unwrap_or(sim.0.ticks)) as f32 * TICK;
            p.die(unit.death.as_ref().map(|d| d.as_str()), into);
        }
    }
    // Those over, from the first, are passed over from here on.
    let rest = sim.0.deliveries.iter().skip(flights.over);
    flights.over += rest.take_while(|d| done(d)).count();
    let mut forgotten = Vec::new();
    for (s, sortie) in sim.0.sorties.iter().enumerate() {
        let Some(u) = sortie.plane.filter(|_| !sortie.stage.over()) else {
            forgotten.extend(take_down(&mut commands, &mut flights.sorties, s));
            continue;
        };
        let unit = &sim.0.units[u];
        let at = unit.drawn_at(t);
        let height = sortie_height(&sim.0, ground, sortie, at);
        // Its engines start up as it appears at the hangar, each sortie;
        // one first seen already off on its job started them long since.
        let appearing = matches!(sortie.stage, Stage::Waiting | Stage::TakingOff);
        if appearing && !flights.sorties.contains_key(&s) {
            let [x, y] = at;
            let heard = crate::sound::Spot::At([x, y, height]);
            sounds.cue(
                &time,
                unit.template.as_str(),
                |a| &a.created,
                heard,
                sortie.owner,
            );
        }
        let plane = *flights.sorties.entry(s).or_insert_with(|| {
            let thing = stands(unit.id, unit.template.as_str(), at, unit.facing);
            spawn_model(
                &mut commands,
                &mut drawn.0,
                &mut assets,
                &thing,
                |m, c, a, t| m.spawn_unit(c, a, t, sortie.owner, 0.0),
            )
        });
        let (mut over, turned) = pose(ground, at, unit.facing, None, Footing::Ground);
        over.y = height;
        let turned = nose_down(unit.facing, sim.0.sortie_dive(s)) * turned;
        if let Some(e) = plane {
            // Smaller near the ground.
            let size = sim.0.flight_scale(s);
            place(e, over, turned, seen(sortie.owner, at), size);
        }
    }
    for e in forgotten {
        flights.full_size.remove(&e);
    }
}

/// The turn that pitches what's heading `facing` nose down as steeply as
/// `dive`, how far it sinks for each unit it goes along the ground:
/// turning the way it's heading back about this axis takes it down towards
/// the ground.
pub(crate) fn nose_down(facing: [f32; 2], dive: f32) -> Quat {
    let [fx, fy] = facing;
    let axis = tgrender::space::world(fx, fy, 0.0).cross(Vec3::Y);
    Quat::from_axis_angle(axis.normalize_or_zero(), -dive.atan())
}

/// Draws `thing` as `spawn` does, for as long as the match lasts; `None`
/// where it has no model to draw.
pub(crate) fn spawn_model(
    commands: &mut Commands,
    models: &mut Models,
    assets: &mut MapAssets,
    thing: &Thing,
    spawn: impl FnOnce(&mut Models, &mut Commands, &mut ModelAssets, &Thing) -> Option<Entity>,
) -> Option<Entity> {
    let e = spawn(models, commands, &mut assets.models(), thing)?;
    commands.entity(e).insert(DespawnOnExit(Screen::Match));
    Some(e)
}

/// Takes away what's drawn under `key`, giving what was despawned.
fn take_down(
    commands: &mut Commands,
    drawn: &mut HashMap<usize, Option<Entity>>,
    key: usize,
) -> Option<Entity> {
    let e = drawn.remove(&key).flatten()?;
    commands.entity(e).despawn();
    Some(e)
}

/// How high the unit at `u` is while it's in the air, a fraction `t` of a
/// tick on: as the aircraft it flies as, or falling under its parachute;
/// `None` for one on the ground.
pub(crate) fn height_aloft(
    sim: &tgsim::World,
    ground: &tgmap::Ground,
    u: usize,
    t: f32,
) -> Option<f32> {
    let unit = &sim.units[u];
    let flying = |s: &&tgsim::Sortie| s.plane == Some(u) && !s.stage.over();
    if let Some(sortie) = sim.sorties.iter().find(flying) {
        return Some(sortie_height(sim, ground, sortie, unit.drawn_at(t)));
    }
    let bringing = |d: &&tgsim::Delivery| d.plane == Some(u) && d.left.is_none();
    if let Some(d) = sim.deliveries.iter().find(bringing).filter(|_| unit.aloft) {
        return Some(cruising_height(ground, d));
    }
    let descent = unit.descent?;
    let dropped = |d: &&tgsim::Delivery| d.organization() == Some(unit.organization);
    let delivery = sim.deliveries.iter().find(dropped)?;
    let base = ground.stand_at(Footing::Ground, delivery.target);
    Some(falling_height(ground, &descent, base, t))
}

/// How high a delivery's aircraft flies: level over where it's bound,
/// whatever it crosses.
fn cruising_height(ground: &tgmap::Ground, delivery: &tgsim::Delivery) -> f32 {
    ground.stand_at(Footing::Ground, delivery.target) + delivery.height
}

/// How high an airfield's plane out flies at `at`: over the water's
/// surface where that's higher.
fn sortie_height(
    sim: &tgsim::World,
    ground: &tgmap::Ground,
    sortie: &tgsim::Sortie,
    at: [f32; 2],
) -> f32 {
    let surface = ground.stand_at(Footing::Water, at);
    match sortie.stage {
        // Falling, its height is its own, over the simulation's
        // tile-by-tile ground, which is shifted to the drawn ground so it
        // doesn't jump as it's hit.
        tgsim::Stage::Falling => sortie.height + surface - sim.pathing.float_height(at),
        _ => surface + sortie.height,
    }
}

/// How high what's dropped is drawn, a fraction `t` of a tick on: from where
/// it was let go, `dropped_from` over `base`, however high the ground is
/// there, down to the ground where it lands.
fn falling_height(ground: &tgmap::Ground, descent: &Descent, base: f32, t: f32) -> f32 {
    let lands = ground.stand_at(Footing::Ground, descent.lands());
    let let_go = base + descent.dropped_from();
    lands + (let_go - lands) * descent.left(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_drawn_as_another_model_is_found_as_it() {
        let sim = crate::orders::testing::fresh();
        let mut world = World::new();
        let [falling, fallen] = [(); 2].map(|_| world.spawn_empty().id());
        let mut flights = Flights::default();
        assert_eq!(flights.model_of(&sim, 0), None);
        flights.falling.insert(0, Some(falling));
        flights.fallen.insert(1, (fallen, 0.0));
        assert_eq!(flights.model_of(&sim, 0), Some(falling));
        assert_eq!(flights.model_of(&sim, 1), Some(fallen));
        // One with no model to fall as is drawn as its own.
        flights.falling.insert(0, None);
        assert_eq!(flights.model_of(&sim, 0), None);
    }
}
