//! An RTS-style camera orbiting a focus point on the ground.
//!
//! It starts in the game's own view: the map seen corner-on from a fixed
//! angle, which only pans and zooms. Where [`RtsCamera::freeable`], Tab
//! frees it to rotate and tilt.

use std::f32::consts::FRAC_PI_4;

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use tgmap::Ground;

use crate::space::world;

const GAME_YAW: f32 = FRAC_PI_4;
const GAME_PITCH: f32 = 40f32.to_radians();
/// How far above the point it looks at the game's camera sits, unzoomed.
const GAME_HEIGHT: f32 = 100.0;
/// The game's field of view, as the horizontal angle of a 4:3 view.
const GAME_FOV_4_3: f32 = 15f32.to_radians();

/// How far the game lets you zoom in and out.
pub const GAME_ZOOM: (f32, f32) = (0.7, 1.4);

const FREE_FOV: f32 = FRAC_PI_4;
/// How near and far a camera sees unless told otherwise: far enough to
/// see a whole map from the editor's furthest zoom.
const WIDE_PLANES: [f32; 2] = [0.1, 10_000.0];
const FREE_DISTANCE: (f32, f32) = (5.0, 2000.0);

#[derive(Component)]
pub struct RtsCamera {
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub free: bool,
    /// Whether Tab frees it, as the editor's does; the game's never turns.
    pub freeable: bool,
    /// The game camera's zoom limits, as multiples of its starting distance.
    pub zoom: (f32, f32),
    /// Whether the letter keys move it as the arrows do and turn it;
    /// off where they're bound to other things.
    pub letter_keys: bool,
    /// Whether the keyboard moves it at all; off while something else
    /// takes the keys, the mouse still moving it.
    pub keys: bool,
    /// The nearest and furthest it sees.
    pub planes: [f32; 2],
}

/// The game camera's distance from its focus at zoom 1.
fn game_distance() -> f32 {
    GAME_HEIGHT / GAME_PITCH.sin()
}

fn game_fov() -> f32 {
    2.0 * ((GAME_FOV_4_3 / 2.0).tan() * 0.75).atan()
}

impl RtsCamera {
    pub fn new(focus: Vec3) -> Self {
        RtsCamera {
            focus,
            yaw: GAME_YAW,
            pitch: GAME_PITCH,
            distance: game_distance(),
            free: false,
            freeable: false,
            zoom: GAME_ZOOM,
            letter_keys: true,
            keys: true,
            planes: WIDE_PLANES,
        }
    }

    /// The game's view of the middle of a map.
    pub fn centred(ground: &Ground) -> Self {
        let half = ground.size() / 2.0;
        RtsCamera::new(world(half, half, ground.height_at([half, half])))
    }

    /// Back to the game's own view, still looking where it is.
    pub fn default_angles(&mut self) {
        *self = RtsCamera {
            letter_keys: self.letter_keys,
            keys: self.keys,
            freeable: self.freeable,
            planes: self.planes,
            ..RtsCamera::new(self.focus)
        };
    }

    /// Lets the game's camera zoom as near and far as a free one can.
    pub fn unhold_zoom(&mut self) {
        let d = game_distance();
        self.zoom = (FREE_DISTANCE.0 / d, FREE_DISTANCE.1 / d);
    }

    /// How near to and far from its focus it can be.
    pub fn distances(&self) -> (f32, f32) {
        match self.free {
            true => FREE_DISTANCE,
            false => (self.zoom.0 * game_distance(), self.zoom.1 * game_distance()),
        }
    }

    pub fn transform(&self) -> Transform {
        let offset = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0)
            * Vec3::new(0.0, 0.0, self.distance);
        Transform::from_translation(self.focus + offset).looking_at(self.focus, Vec3::Y)
    }

    pub fn projection(&self) -> Projection {
        Projection::Perspective(PerspectiveProjection {
            fov: if self.free { FREE_FOV } else { game_fov() },
            near: self.planes[0],
            far: self.planes[1],
            ..default()
        })
    }
}

/// Spawns the camera that looks at a map.
pub fn spawn(commands: &mut Commands, cam: RtsCamera) -> Entity {
    commands
        .spawn((
            crate::stored::world_camera(),
            cam.projection(),
            cam.transform(),
            cam,
        ))
        .id()
}

/// The camera's keyboard and mouse controls, for pausing while the
/// pointer is busy elsewhere.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Controls;

pub fn update(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    mut cameras: Query<(&mut RtsCamera, &mut Transform, &mut Projection)>,
) {
    let dt = time.delta_secs();
    for (mut cam, mut transform, mut projection) in &mut cameras {
        if cam.freeable && cam.keys && keys.just_pressed(KeyCode::Tab) {
            cam.free = !cam.free;
            if !cam.free {
                cam.yaw = GAME_YAW;
                cam.pitch = GAME_PITCH;
            }
            *projection = cam.projection();
        }

        let on = cam.keys;
        let letters = on && cam.letter_keys;
        let letter = |code: KeyCode| letters && keys.pressed(code);
        let either = |code: KeyCode, arrow: KeyCode| {
            let down = letter(code) || (on && keys.pressed(arrow));
            down as i32 as f32
        };
        let mut pan = Vec2::new(
            either(KeyCode::KeyD, KeyCode::ArrowRight) - either(KeyCode::KeyA, KeyCode::ArrowLeft),
            either(KeyCode::KeyS, KeyCode::ArrowDown) - either(KeyCode::KeyW, KeyCode::ArrowUp),
        ) * cam.distance
            * dt;
        if buttons.pressed(MouseButton::Middle) {
            pan -= motion.delta * cam.distance * 0.002;
        }
        let rotation = Quat::from_rotation_y(cam.yaw);
        cam.focus += rotation * Vec3::new(pan.x, 0.0, pan.y);

        if cam.free {
            let turn = |code: KeyCode| letter(code) as i32 as f32;
            cam.yaw += (turn(KeyCode::KeyQ) - turn(KeyCode::KeyE)) * 1.5 * dt;
            cam.pitch += (turn(KeyCode::KeyR) - turn(KeyCode::KeyF)) * 1.0 * dt;
            if buttons.pressed(MouseButton::Right) {
                cam.yaw -= motion.delta.x * 0.005;
                cam.pitch += motion.delta.y * 0.005;
            }
            cam.pitch = cam.pitch.clamp(0.1, 1.55);
        }

        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        let (near, far) = cam.distances();
        cam.distance = (cam.distance * 0.9f32.powf(lines)).clamp(near, far);

        *transform = cam.transform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_sees_between_its_planes_whatever_its_angles() {
        let mut cam = RtsCamera {
            planes: [1.0, 512.0],
            ..RtsCamera::new(Vec3::ZERO)
        };
        cam.yaw += 1.0;
        cam.default_angles();
        let Projection::Perspective(p) = cam.projection() else {
            panic!("not a perspective");
        };
        assert_eq!((p.near, p.far), (1.0, 512.0));
        // Unless told, as far as the editor needs.
        let Projection::Perspective(p) = RtsCamera::new(Vec3::ZERO).projection() else {
            panic!("not a perspective");
        };
        assert_eq!(p.far, 10_000.0);
    }
}
