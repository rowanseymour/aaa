//! Pointing the camera, as the minimap, the mouse wheel and the keys can.

use bevy::prelude::*;
use tgrender::camera::RtsCamera;
use tgrender::space::{map_point, world as point};

use crate::Loaded;

/// Runs `f` on the match's camera and moves it there.
fn with_camera(
    world: &mut World,
    f: impl FnOnce(&mut RtsCamera, &tgmap::Ground) -> Result<(), String>,
) -> Result<(), String> {
    world.resource_scope(|world, loaded: Mut<Loaded>| {
        let mut cameras = world.query::<(&mut RtsCamera, &mut Transform, &mut Projection)>();
        let (mut cam, mut transform, mut projection) =
            cameras.single_mut(world).map_err(|_| "no camera")?;
        f(&mut cam, &loaded.map.ground)?;
        cam.keep_in_bounds();
        *transform = cam.transform();
        *projection = cam.projection();
        Ok(())
    })
}

/// `at`, if it's on the map.
pub(crate) fn on_map(ground: &tgmap::Ground, [x, y]: [f32; 2]) -> Result<[f32; 2], String> {
    let size = ground.size();
    if !(0.0..=size).contains(&x) || !(0.0..=size).contains(&y) {
        return Err(format!("{x} {y} is off the map, which runs 0 to {size}"));
    }
    Ok([x, y])
}

/// Where the camera points, how far it's zoomed in and whether the map's
/// script is moving it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub(crate) struct View {
    pub(crate) at: [f32; 2],
    pub(crate) zoom: f32,
    pub(crate) panning: bool,
}

/// The match's [`View`], if it has a camera.
pub(super) fn view(world: &mut World) -> Option<View> {
    let panning = panning(world);
    let mut cameras = world.query::<&RtsCamera>();
    let cam = cameras.single(world).ok()?;
    let (near, far) = cam.distances();
    Some(View {
        at: map_point(cam.focus),
        // Evenly in ratio, as the mouse wheel zooms.
        zoom: (cam.distance / far).ln() / (near / far).ln(),
        panning,
    })
}

/// Whether the map's script is moving the view.
fn panning(world: &World) -> bool {
    let player = world.get_resource::<crate::Local>().and_then(|l| l.0);
    let (Some(sim), Some(mut scripted)) = (
        world.get_resource::<crate::Sim>(),
        world.try_query::<&crate::scripted_camera::Scripted>(),
    ) else {
        return false;
    };
    scripted
        .iter(world)
        .any(|s| s.panning(&sim.0.triggers, player))
}

/// Points the camera at `at`, zoomed to `zoom` and tilted to `pitch`,
/// leaving what's `None` as it is.
pub(super) fn aim(
    world: &mut World,
    at: Option<[f32; 2]>,
    zoom: Option<f32>,
    pitch: Option<f32>,
) -> Result<(), String> {
    with_camera(world, |cam, ground| {
        if let Some(degrees) = pitch {
            set_pitch(cam, degrees)?;
        }
        if let Some(level) = zoom {
            zoom_to(cam, level)?;
        }
        if let Some(at) = at {
            let [x, y] = on_map(ground, at)?;
            cam.focus = point(x, y, ground.height_at([x, y]));
        }
        Ok(())
    })
}

fn zoom_to(cam: &mut RtsCamera, level: f32) -> Result<(), String> {
    if !(0.0..=1.0).contains(&level) {
        return Err("zoom takes 0 to 1".into());
    }
    let (near, far) = cam.distances();
    // Evenly in ratio, as the mouse wheel zooms.
    cam.distance = far * (near / far).powf(level);
    Ok(())
}

fn set_pitch(cam: &mut RtsCamera, degrees: f32) -> Result<(), String> {
    if !(5.0..=89.0).contains(&degrees) {
        return Err("pitch takes 5 to 89 degrees".into());
    }
    cam.pitch = degrees.to_radians();
    Ok(())
}
