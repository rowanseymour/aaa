//! Models that blend by adding to what's behind them, such as ripples and
//! glows, drawn the way the game adds them.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use nif::BlendFactor;

pub type GlowMaterial = ExtendedMaterial<StandardMaterial, Glow>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct Glow {
    /// The ambient light it reflects, as [`crate::lit::Lit::ambient`]
    /// (rgb), and what scales the colour it adds (w), as the shader numbers
    /// it.
    #[uniform(100)]
    pub params: Vec4,
}

impl Glow {
    /// `None` for a source factor the shader doesn't draw.
    pub fn new(ambient: Vec3, source: BlendFactor) -> Option<Self> {
        let source = match source {
            BlendFactor::One => 0.0,
            BlendFactor::Color => 1.0,
            BlendFactor::Alpha => 2.0,
            BlendFactor::Other(_) => return None,
        };
        Some(Glow {
            params: ambient.extend(source),
        })
    }
}

impl MaterialExtension for Glow {
    fn fragment_shader() -> ShaderRef {
        "embedded://tgrender/glow.wesl".into()
    }
}
