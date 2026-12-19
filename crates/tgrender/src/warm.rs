//! Compiling the pipelines models can be drawn with while the match loads,
//! rather than in the frame something first needs one: on some systems
//! that frame waits for it, so the first muzzle flash or wreck stutters.
//!
//! A pipeline is told apart by the mesh's layout and the material's kind,
//! alpha mode and culling, never by its textures or colours, so a speck of
//! each combination the model loader can make compiles them all.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::Face;

use crate::compiling::Compiling;
use crate::glow::{Glow, GlowMaterial};
use crate::lit::{Lit, LitMaterial};
use crate::models::{PartMaterial, PartMaterials};
use crate::team::{Team, TeamMaterial};

/// Frames to leave the specks drawn before trusting that every pipeline
/// they need has been queued, and the most to wait for them to compile.
const QUEUED_FRAMES: u32 = 3;
const MAX_FRAMES: u32 = 600;

/// So small that nothing shows, should the loading screen come down first.
const SPECK: f32 = 1e-4;

/// The root of the specks, and the frames they've been drawn for.
#[derive(Component, Default)]
pub struct Warming(u32);

pub(crate) struct WarmPlugin;

impl Plugin for WarmPlugin {
    fn build(&self, app: &mut App) {
        Compiling::install(app);
        app.add_systems(Last, cool);
    }
}

/// Draws a speck of every mesh layout in every material the model loader
/// makes at `at`, in view of the camera that will draw the match, until
/// their pipelines have compiled.
pub fn warm(commands: &mut Commands, assets: &mut crate::MapAssets, at: Vec3) {
    let root = commands
        .spawn((
            Warming::default(),
            Transform::from_translation(at).with_scale(Vec3::splat(SPECK)),
            Visibility::default(),
        ))
        .id();
    let poses = assets
        .skins
        .add(SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY]));
    let joint = commands.spawn((Transform::default(), ChildOf(root))).id();
    let materials = materials(&mut assets.materials.parts());
    // Marks and decals are drawn on the loader's textured layout.
    let flat = assets.meshes.add(speck(true, false, false));
    let mark = assets
        .materials
        .standard
        .add(crate::overlay::mark_material(None, Color::WHITE));
    commands.spawn((
        Mesh3d(flat.clone()),
        MeshMaterial3d(mark),
        Transform::default(),
        ChildOf(root),
    ));
    for decal in crate::decals::every_kind() {
        let decal = assets.decal_materials.add(decal);
        let speck = (
            Mesh3d(flat.clone()),
            MeshMaterial3d(decal),
            Transform::default(),
        );
        commands.spawn((speck, NotShadowCaster, ChildOf(root)));
    }
    for layout in 0..8 {
        let (uvs, colours, skinned) = (layout & 1 != 0, layout & 2 != 0, layout & 4 != 0);
        let mesh = assets.meshes.add(speck(uvs, colours, skinned));
        for (material, blended) in &materials {
            let mut speck =
                commands.spawn((Mesh3d(mesh.clone()), Transform::default(), ChildOf(root)));
            material.insert(&mut speck);
            // As a blended part is drawn, so as not to compile shadows it
            // never casts.
            if *blended {
                speck.insert(NotShadowCaster);
            }
            if skinned {
                speck.insert(SkinnedMesh {
                    inverse_bindposes: poses.clone(),
                    joints: vec![joint],
                });
            }
        }
    }
}

/// Each material the model loader can make that draws differently, with
/// whether it blends.
fn materials(stores: &mut PartMaterials) -> Vec<(PartMaterial, bool)> {
    let mut out = Vec::new();
    for double_sided in [false, true] {
        let base = |alpha_mode| StandardMaterial {
            alpha_mode,
            double_sided,
            cull_mode: (!double_sided).then_some(Face::Back),
            ..default()
        };
        let mut lit = |alpha_mode, extension| {
            let lit = stores.lit.add(LitMaterial {
                base: base(alpha_mode),
                extension,
            });
            (
                PartMaterial::Lit(lit),
                matches!(alpha_mode, AlphaMode::Blend | AlphaMode::Add),
            )
        };
        out.push(lit(AlphaMode::Opaque, Lit::default()));
        out.push(lit(AlphaMode::Mask(0.5), Lit::default()));
        out.push(lit(AlphaMode::Blend, Lit::default()));
        out.push(lit(AlphaMode::Blend, Lit::writing_depth(Vec3::ONE)));
        // Adding without a glow the shader draws.
        out.push(lit(AlphaMode::Add, Lit::default()));
        let glow = Glow::new(Vec3::ONE, nif::BlendFactor::One).expect("a source the shader draws");
        let glow = stores.glow.add(GlowMaterial {
            base: base(AlphaMode::Add),
            extension: glow,
        });
        out.push((PartMaterial::Glow(glow), true));
        let team = stores.team.add(TeamMaterial {
            base: base(AlphaMode::Opaque),
            extension: Team::new([1.0; 3], Vec3::ONE),
        });
        out.push((PartMaterial::Team(team), false));
    }
    out
}

/// A triangle laid out as the model loader lays out a mesh: normals always,
/// the rest as asked.
fn speck(uvs: bool, colours: bool, skinned: bool) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3])
    .with_inserted_indices(Indices::U32(vec![0, 1, 2]));
    if uvs {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 3]);
    }
    if colours {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0; 4]; 3]);
    }
    if skinned {
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            VertexAttributeValues::Uint16x4(vec![[0; 4]; 3]),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, vec![[1.0, 0.0, 0.0, 0.0]; 3]);
    }
    mesh
}

/// Takes the specks away once nothing is left compiling.
fn cool(
    mut commands: Commands,
    mut warming: Query<(Entity, &mut Warming)>,
    compiling: Res<Compiling>,
) {
    for (root, mut frames) in &mut warming {
        frames.0 += 1;
        if frames.0 >= MAX_FRAMES || (frames.0 > QUEUED_FRAMES && compiling.count() == 0) {
            commands.entity(root).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warming(compiling: usize) -> (App, Entity) {
        let mut app = App::new();
        let counted = Compiling::default();
        counted.set(compiling);
        app.insert_resource(counted).add_systems(Update, cool);
        let root = app.world_mut().spawn(Warming::default()).id();
        (app, root)
    }

    #[test]
    fn specks_go_once_nothing_is_left_compiling() {
        let (mut app, root) = warming(0);
        for _ in 0..QUEUED_FRAMES {
            app.update();
            assert!(app.world().get_entity(root).is_ok());
        }
        app.update();
        assert!(app.world().get_entity(root).is_err());
    }

    #[test]
    fn specks_stay_while_pipelines_compile_until_waiting_is_given_up() {
        let (mut app, root) = warming(1);
        for _ in 1..MAX_FRAMES {
            app.update();
        }
        assert!(app.world().get_entity(root).is_ok());
        app.update();
        assert!(app.world().get_entity(root).is_err());
    }
}
