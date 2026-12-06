//! The water surface's material: its depth colours over an animated texture.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, Water>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
#[uniform(100, WaterUniform)]
pub struct Water {
    /// Texture repeat in world units (xy), frames per second (z) and the
    /// number of frames (w).
    pub animation: Vec4,
    /// How far the wind has carried the texture, in repeats.
    pub drift: Vec2,
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub frames: Handle<Image>,
}

/// [`Water`]'s uniform as the shader reads it.
#[derive(ShaderType)]
pub struct WaterUniform {
    params: Vec4,
    drift: Vec4,
}

impl From<&Water> for WaterUniform {
    fn from(w: &Water) -> WaterUniform {
        WaterUniform {
            params: w.animation,
            drift: w.drift.extend(0.0).extend(0.0),
        }
    }
}

impl MaterialExtension for Water {
    fn fragment_shader() -> ShaderRef {
        "embedded://tgrender/water.wesl".into()
    }
}
