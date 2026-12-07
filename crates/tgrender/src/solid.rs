//! Models that blend with what's behind them yet still hide their own
//! farther parts, as shapes that write depth do. They're lit as
//! [`crate::lit`] lights them.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

pub type SolidMaterial = ExtendedMaterial<StandardMaterial, Solid>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct Solid {
    /// As [`crate::lit::Lit::ambient`].
    #[uniform(100)]
    pub ambient: Vec4,
}

impl Solid {
    pub fn new(ambient: Vec3) -> Self {
        Solid {
            ambient: ambient.extend(0.0),
        }
    }
}

impl MaterialExtension for Solid {
    fn fragment_shader() -> ShaderRef {
        "embedded://tgrender/lit.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_write_enabled = Some(true);
        }
        Ok(())
    }
}
