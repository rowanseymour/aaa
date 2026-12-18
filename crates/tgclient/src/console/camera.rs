//! Verbs that point and turn the camera.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use tgrender::camera::RtsCamera;
use tgrender::space::{map_point, world as point};

use crate::Loaded;

use super::verbs::{Reply, number, usage};

/// Runs `f` on the match's camera and moves it there, since its controls,
/// which otherwise would, wait while the console is open.
pub(super) fn with_camera(
    world: &mut World,
    f: impl FnOnce(&mut RtsCamera, &tgmap::Ground) -> Reply,
) -> Reply {
    world.resource_scope(|world, loaded: Mut<Loaded>| {
        let mut cameras = world.query::<(&mut RtsCamera, &mut Transform, &mut Projection)>();
        let (mut cam, mut transform, mut projection) =
            cameras.single_mut(world).map_err(|_| "no camera")?;
        let reply = f(&mut cam, &loaded.map.ground)?;
        cam.keep_in_bounds();
        *transform = cam.transform();
        *projection = cam.projection();
        Ok(reply)
    })
}

/// A place on the map, kept within it.
pub(crate) fn place(ground: &tgmap::Ground, x: &str, y: &str) -> Result<[f32; 2], String> {
    on_map(ground, [number(x)?, number(y)?])
}

/// `at`, if it's on the map.
pub(crate) fn on_map(ground: &tgmap::Ground, [x, y]: [f32; 2]) -> Result<[f32; 2], String> {
    let size = ground.size();
    if !(0.0..=size).contains(&x) || !(0.0..=size).contains(&y) {
        return Err(format!("{x} {y} is off the map, which runs 0 to {size}"));
    }
    Ok([x, y])
}

pub(crate) fn look_at(world: &mut World, args: &[&str]) -> Reply {
    let aimed = aimed(world, args);
    let panning = panning(world);
    with_camera(world, |cam, ground| match (args, aimed) {
        ([], _) => {
            let [x, y] = map_point(cam.focus);
            let panning = if panning { ", panning" } else { "" };
            Ok(format!("{x:.1} {y:.1}{panning}"))
        }
        (_, Some(at)) => {
            let [x, y] = at?;
            cam.focus = point(x, y, ground.height_at([x, y]));
            Ok(String::new())
        }
        _ => Err(usage("lookat")),
    })
}

/// Where the camera points, how far it's zoomed in and whether the map's
/// script is moving it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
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

/// Where on the map `args` point, as a verb that takes a place or a thing
/// reads them: `map` and x y, or `object` and a thing by id or template.
pub(crate) fn aimed(world: &World, args: &[&str]) -> Option<Result<[f32; 2], String>> {
    match args {
        ["map", x, y] => Some(place(&world.get_resource::<Loaded>()?.map.ground, x, y)),
        ["object", word] => thing(world, word),
        _ => None,
    }
}

/// Where the thing a word names is, by id or template, for pointing at it.
pub(crate) fn thing(world: &World, word: &str) -> Option<Result<[f32; 2], String>> {
    let sim = world.get_resource::<crate::Sim>()?;
    let player = world.get_resource::<crate::Local>().and_then(|l| l.0);
    Some(super::play::thing_at(&sim.0, player, word))
}

pub(crate) fn camera(world: &mut World, args: &[&str]) -> Reply {
    with_camera(world, |cam, ground| {
        let (x, y, rest) = match args {
            [x, y, rest @ ..] if rest.len() <= 2 => (x, y, rest),
            _ => return Err(usage("camera")),
        };
        let [x, y] = place(ground, x, y)?;
        if let Some(pitch) = rest.get(1) {
            set_pitch(cam, number(pitch)?)?;
        }
        if let Some(height) = rest.first() {
            let (near, far) = cam.distances();
            cam.distance = (number(height)? / cam.pitch.sin()).clamp(near, far);
        }
        cam.focus = point(x, y, ground.height_at([x, y]));
        Ok(String::new())
    })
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
        Ok(String::new())
    })
    .map(drop)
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

pub(super) fn zoom(world: &mut World, args: &[&str]) -> Reply {
    with_camera(world, |cam, _| {
        let (near, far) = cam.distances();
        // Evenly in ratio, as the mouse wheel zooms.
        match args {
            [] => Ok(format!(
                "{:.2}",
                (cam.distance / far).ln() / (near / far).ln()
            )),
            [level] => {
                zoom_to(cam, number(level)?)?;
                Ok(String::new())
            }
            _ => Err(usage("zoom")),
        }
    })
}

pub(super) fn yaw(world: &mut World, args: &[&str]) -> Reply {
    with_camera(world, |cam, _| {
        // At no yaw the camera looks along the map's y axis.
        cam.yaw = match args {
            [] => RtsCamera::new(cam.focus).yaw,
            [degrees] => number(degrees)?.to_radians() - FRAC_PI_2,
            _ => return Err(usage("yaw")),
        };
        Ok(String::new())
    })
}

fn set_pitch(cam: &mut RtsCamera, degrees: f32) -> Result<(), String> {
    if !(5.0..=89.0).contains(&degrees) {
        return Err("pitch takes 5 to 89 degrees".into());
    }
    cam.pitch = degrees.to_radians();
    Ok(())
}

pub(super) fn pitch(world: &mut World, args: &[&str]) -> Reply {
    with_camera(world, |cam, _| {
        match args {
            [] => cam.pitch = RtsCamera::new(cam.focus).pitch,
            [degrees] => set_pitch(cam, number(degrees)?)?,
            _ => return Err(usage("pitch")),
        }
        Ok(String::new())
    })
}
