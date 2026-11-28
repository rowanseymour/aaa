//! The flares sides have placed, drawn for those who see them: on the
//! ground where they were placed, or over the thing they're on.

use std::collections::HashMap;

use bevy::prelude::*;
use tgdata::Footing;
use tgrender::MapAssets;
use tgrender::models::pose;

use crate::views::thing_at;
use crate::{Drawn, Loaded, Local, Screen, Sim};

/// What's drawn of each flare, by its id; `None` for one with no model.
#[derive(Resource, Default)]
pub struct Flares(HashMap<u32, Option<Entity>>);

/// Draws each flare the player sees, and takes away those that have gone.
#[allow(clippy::too_many_arguments)]
pub fn show(
    mut commands: Commands,
    sim: Res<Sim>,
    loaded: Res<Loaded>,
    local: Res<Local>,
    mut drawn: ResMut<Drawn>,
    mut assets: MapAssets,
    mut flares: ResMut<Flares>,
    mut placed: Query<(&mut Transform, &mut Visibility)>,
) {
    let sim = &sim.0;
    let ground = &loaded.map.ground;
    flares.0.retain(|&id, e| {
        let there = sim.flare(id).is_some();
        if !there && let Some(e) = *e {
            commands.entity(e).despawn();
        }
        there
    });
    for flare in &sim.flares {
        let at = sim.flare_position(flare);
        let e = *flares.0.entry(flare.id).or_insert_with(|| {
            let thing = thing_at(
                ground,
                Footing::Ground,
                flare.id,
                flare.template.as_str(),
                at,
                [0.0, 1.0],
            );
            let mut models = assets.models();
            let e = drawn
                .0
                .spawn_object(&mut commands, &mut models, &thing, None)?;
            commands.entity(e).insert(DespawnOnExit(Screen::Match));
            Some(e)
        });
        let Some(e) = e else {
            continue;
        };
        let Ok((mut transform, mut visibility)) = placed.get_mut(e) else {
            continue;
        };
        let (_, turned) = pose(ground, at, [0.0, 1.0], None, Footing::Ground);
        transform.translation = drawn_at(sim, ground, flare);
        transform.rotation = turned;
        // Watching, every flare shows.
        let seen = local.0.is_none_or(|p| sim.sees_flare(p, flare));
        visibility.set_if_neq(crate::ui::visible(seen));
    }
}

/// Where a flare is drawn: on the ground, or for one on a thing, its
/// template's offset above it.
pub(crate) fn drawn_at(sim: &tgsim::World, ground: &tgmap::Ground, flare: &tgsim::Flare) -> Vec3 {
    let up = || (sim.rules().flares.get(&flare.template)).map_or(0.0, |f| f.offset[2]);
    // One on another flare floats over that one.
    if let Some(under) = flare.over.and_then(|id| sim.flare(id)) {
        return drawn_at(sim, ground, under) + Vec3::Y * up();
    }
    let at = sim.flare_position(flare);
    let (mut over, _) = pose(ground, at, [0.0, 1.0], None, Footing::Ground);
    if flare.on.is_some() {
        over.y += up();
    }
    over
}

/// How far from a flare's middle its model reaches, in metres, for what
/// the pointer picks.
pub(crate) const REACH: f32 = 1.5;

/// The flare among those `local` sees that the line of sight `ray` meets
/// nearest the camera, if any.
pub(crate) fn under(
    sim: &tgsim::World,
    ground: &tgmap::Ground,
    local: Option<u32>,
    ray: Ray3d,
) -> Option<u32> {
    (sim.flares.iter())
        .filter(|f| local.is_none_or(|p| sim.sees_flare(p, f)))
        .filter_map(|f| {
            // Its middle stands a reach above where it's drawn from.
            let middle = drawn_at(sim, ground, f) + Vec3::Y * REACH;
            let along = (middle - ray.origin).dot(*ray.direction);
            let off = (ray.get_point(along) - middle).length();
            (along > 0.0 && off <= REACH).then_some((f.id, along))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// Forgets what was drawn of the last match's flares.
pub fn reset(mut flares: ResMut<Flares>) {
    *flares = Flares::default();
}
