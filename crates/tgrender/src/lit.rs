//! Models lit as the game lights them: the sun's light as Bevy's PBR gives
//! it, and ambient light reflected at the material's own ambient colour.
//!
//! Bevy damps ambient light by a view-dependent factor that at full
//! roughness reflects only about half of it, which the game never does
//! ([lighting](../../../docs/spec/lighting.toml#unskinned-model-light)).

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

pub type LitMaterial = ExtendedMaterial<StandardMaterial, Lit>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
#[bind_group_data(LitKey)]
pub struct Lit {
    /// See [`ambient_factor`]; w unused.
    #[uniform(100)]
    pub ambient: Vec4,
    /// Whether it writes depth even though it blends with what's behind
    /// it, so it still hides its own farther parts.
    pub writes_depth: bool,
}

impl Lit {
    pub fn new(ambient: Vec3) -> Self {
        Lit {
            ambient: ambient.extend(0.0),
            writes_depth: false,
        }
    }

    /// As [`Lit::new`], writing depth however it blends.
    pub fn writing_depth(ambient: Vec3) -> Self {
        Lit {
            writes_depth: true,
            ..Lit::new(ambient)
        }
    }
}

/// What tells [`Lit`]'s pipelines apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LitKey {
    writes_depth: bool,
}

impl From<&Lit> for LitKey {
    fn from(lit: &Lit) -> Self {
        LitKey {
            writes_depth: lit.writes_depth,
        }
    }
}

impl Default for Lit {
    fn default() -> Self {
        Lit::new(Vec3::ONE)
    }
}

impl MaterialExtension for Lit {
    fn fragment_shader() -> ShaderRef {
        "embedded://tgrender/lit.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.writes_depth
            && let Some(depth) = &mut descriptor.depth_stencil
        {
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}

/// How much ambient light a shape reflects, as a factor of its base colour,
/// given its material's `(ambient, diffuse)` colours and whether it has
/// vertex colours standing for both.
///
/// The base colour is the diffuse colour, so the factor is ambient over
/// diffuse, channel by channel; a channel with no diffuse colour has no
/// base colour to scale, so reflects none. Vertex colours standing for both
/// reflect ambient light as they do the sun's, as does a shape with no
/// material.
pub fn ambient_factor(colours: Option<([f32; 3], [f32; 3])>, vertex_coloured: bool) -> Vec3 {
    let Some((ambient, diffuse)) = colours.filter(|_| !vertex_coloured) else {
        return Vec3::ONE;
    };
    let factor = |a: f32, d: f32| if d > 0.0 { a / d } else { 0.0 };
    Vec3::new(
        factor(ambient[0], diffuse[0]),
        factor(ambient[1], diffuse[1]),
        factor(ambient[2], diffuse[2]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_is_reflected_in_proportion_to_the_diffuse_colour() {
        let colours = ([0.588, 0.3, 0.5], [0.588, 0.6, 0.0]);
        assert_eq!(
            ambient_factor(Some(colours), false),
            Vec3::new(1.0, 0.5, 0.0)
        );
    }

    #[test]
    fn vertex_colours_or_no_material_reflect_ambient_as_the_sun() {
        let colours = ([0.3; 3], [0.6; 3]);
        assert_eq!(ambient_factor(Some(colours), true), Vec3::ONE);
        assert_eq!(ambient_factor(None, false), Vec3::ONE);
    }
}
