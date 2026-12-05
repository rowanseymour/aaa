//! Models whose nodes are spawned as entities, so that a `.kf` animation can
//! move them and skinned meshes bend with them: units, playing their idle
//! animation, or their moving one while they move, and once through an
//! attack or their death when told to.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::math::Affine3A;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Mesh, VertexAttributeValues};
use bevy::prelude::*;
use nif::{Controller, ControllerKind, Keyframes, Keys, Nif, Object};

use crate::models::{Animated, ModelAssets, Part, PartMaterial, controllers, key_time};
use crate::particles::{Anchor, Frames};
use crate::space::{affine, bevy_transform, column, world};

/// A model's node tree, its meshes and the animations it plays.
pub struct Rig {
    /// Parents come before their children.
    nodes: Vec<RigNode>,
    /// Node indices by nif object index.
    index: HashMap<usize, usize>,
    meshes: Vec<RigMesh>,
    /// What it plays in its plain look.
    own: ClipSet,
    /// It plays the animation in its model's own file rather than clips.
    own_file: bool,
    /// What it plays in each look that has its own, by the look's ids.
    looks: Vec<(String, ClipSet)>,
}

/// The animations a rig plays in one look.
struct ClipSet {
    idle: Clip,
    /// Timed per world unit moved rather than per second.
    moving: Option<Clip>,
    /// What it plays once to use an ability, by the animation's ids.
    abilities: Vec<(String, Clip)>,
    /// Ways it can die, each held at its end, by the animation's ids.
    deaths: Vec<(String, Clip)>,
}

struct RigNode {
    /// Its nif object index.
    nif: usize,
    name: String,
    parent: Option<usize>,
    rest: nif::Transform,
    /// It's turned square-on to the camera, whatever its file and
    /// animation turn it to.
    faces_camera: bool,
    /// It's turned about its parent's up axis towards the camera.
    turns_to_camera: bool,
}

struct RigMesh {
    part: Part,
    /// The node a rigid mesh is built relative to.
    node: Option<usize>,
    skin: Option<Skin>,
    /// Where a skinned mesh sits as modelled. Skinning places the vertices
    /// by their bones instead, so this only matters for culling.
    transform: Transform,
}

/// A mesh's hold on the nodes that bend it.
struct Skin {
    /// The node index of each of its bones.
    bones: Vec<usize>,
    poses: Handle<SkinnedMeshInverseBindposes>,
    /// Set where the mesh isn't drawn at its bones.
    apart: Option<Apart>,
}

/// How a skinned mesh is carried away from its bones: what its bones make
/// of it is measured from its skeleton's root, moved by the skin's own
/// transform, and then placed where the mesh itself is in the model.
struct Apart {
    /// The node index of the skeleton's root.
    root: usize,
    /// The node the mesh hangs from.
    node: usize,
    /// The mesh's own transform under that node, after the skin's.
    below: Affine3A,
}

/// The transform left between a skinned mesh and its bones as modelled,
/// from where the mesh and its skeleton's root are in the model and the
/// skin's own transform; `None` where they cancel out, as in most skins.
fn left_over(
    shape: &nif::Transform,
    skin: &nif::Transform,
    root: &nif::Transform,
) -> Option<nif::Transform> {
    let left = shape.then(skin).then(&root.inverse());
    let moved = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        .into_iter()
        .any(|p| {
            let q = left.apply(p);
            (0..3).any(|i| (q[i] - p[i]).abs() > 1e-3)
        });
    moved.then_some(left)
}

/// One `.kf` sequence, bound to a rig's nodes by name.
struct Clip {
    channels: Vec<Channel>,
    /// Key time per second of playing.
    speed: f32,
    /// Seconds one play takes.
    length: f32,
}

struct Channel {
    node: usize,
    controller: Controller,
    keys: Moves,
    /// The translation the accumulation root is held at, so the animation's
    /// own travel doesn't carry the model away from where it is placed.
    hold: Option<[f32; 3]>,
}

/// What a channel plays on its node.
enum Moves {
    Keys(Keyframes),
    Path(nif::Path),
}

impl Moves {
    fn apply(&self, rest: &nif::Transform, time: f32) -> nif::Transform {
        match self {
            Moves::Keys(keys) => keys.apply(rest, time),
            Moves::Path(path) => path.apply(rest, time),
        }
    }
}

/// The `.kf` files a rig plays, each with how long one play takes: in
/// world units moved for `moving`, else in seconds. With no `idle` it idles
/// with the keyframes the model's own nodes carry.
#[derive(Default)]
pub struct Clips {
    pub idle: Option<(Arc<Nif>, f32)>,
    pub moving: Option<(Arc<Nif>, f32)>,
    /// What it plays once to use an ability, by the animation's ids.
    pub abilities: Vec<(String, Arc<Nif>, f32)>,
    /// Its deaths, by the animation's ids.
    pub deaths: Vec<(String, Arc<Nif>, f32)>,
    /// What it plays in each look that has its own, by the look's ids.
    pub looks: Vec<(String, Clips)>,
}

/// A rig's nodes as nif indices and the meshes hanging from them.
pub struct Nodes {
    nodes: Vec<RigNode>,
    /// By nif object index.
    index: HashMap<usize, usize>,
    pub shapes: Vec<RigShape>,
    /// Where every scene object is, hidden ones included, as particle
    /// emitters may be placed by hidden helpers.
    pub frames: Frames,
}

/// A visible shape among a rig's nodes.
pub struct RigShape {
    /// Its nif index.
    pub shape: usize,
    /// The rig node above it.
    pub node: usize,
    /// From the shape to the model.
    pub transform: nif::Transform,
    /// The properties in effect for it, nearest first.
    pub properties: Vec<nif::Ref>,
}

impl Nodes {
    /// The scene tree under the model's roots.
    pub fn new(nif: &Nif) -> Nodes {
        let mut nodes = Nodes {
            nodes: Vec::new(),
            index: HashMap::new(),
            shapes: Vec::new(),
            frames: Frames::default(),
        };
        for &root in &nif.roots {
            nodes.walk(nif, root, None, nif::Transform::IDENTITY, &[], false);
        }
        nodes
    }

    fn walk(
        &mut self,
        nif: &Nif,
        r: nif::Ref,
        parent: Option<usize>,
        above: nif::Transform,
        inherited: &[nif::Ref],
        hidden: bool,
    ) {
        let (Some(i), Some(object)) = (r, nif.get(r)) else {
            return;
        };
        // Nodes are never their own ancestors in the game's models, but a
        // corrupt one could make a loop.
        let Some(av) = object.scene().filter(|_| self.nodes.len() < 4096) else {
            return;
        };
        let hidden = hidden || av.hidden();
        let transform = above.then(&av.transform);
        let parent_index = parent.and_then(|p| self.nif_index(p));
        let anchor = match (object, parent_index) {
            (Object::Node(_), _) => Some(Anchor {
                node: i,
                below: nif::Transform::IDENTITY,
                model: transform,
            }),
            (_, Some(node)) => Some(Anchor {
                node,
                below: av.transform,
                model: transform,
            }),
            _ => None,
        };
        if let Some(anchor) = anchor {
            self.frames.0.entry(i).or_insert(anchor);
        }
        let properties: Vec<nif::Ref> = av.properties.iter().chain(inherited).copied().collect();
        match object {
            Object::Node(node) => {
                let at = self.nodes.len();
                self.nodes.push(RigNode {
                    nif: i,
                    name: av.name.clone(),
                    parent,
                    rest: av.transform,
                    faces_camera: node.billboard == Some(0),
                    turns_to_camera: node.billboard == Some(1),
                });
                self.index.insert(i, at);
                for &c in &node.children {
                    self.walk(nif, c, Some(at), transform, &properties, hidden);
                }
            }
            Object::Shape(_) if !hidden && !nif.casts_shadow_only(av) => {
                if let Some(node) = parent {
                    self.shapes.push(RigShape {
                        shape: i,
                        node,
                        transform,
                        properties,
                    });
                }
            }
            _ => {}
        }
    }

    /// Where each node is in the model, by its name; the first of a name,
    /// each node before its children, wins. As the game loads a model, its
    /// top node becomes `base`, under a new top node with no offset that
    /// takes the old one's name.
    pub fn points(&self) -> HashMap<String, nif::Transform> {
        let mut model: Vec<nif::Transform> = Vec::with_capacity(self.nodes.len());
        let mut out = HashMap::new();
        if let Some(top) = self.nodes.first() {
            out.insert(top.name.clone(), nif::Transform::IDENTITY);
            out.insert("base".to_string(), top.rest);
        }
        for (i, n) in self.nodes.iter().enumerate() {
            let t = match n.parent {
                Some(p) => model[p].then(&n.rest),
                None => n.rest,
            };
            model.push(t);
            if i > 0 {
                out.entry(n.name.clone()).or_insert(t);
            }
        }
        out
    }

    /// Whether any node is turned to face the camera, which only a rig
    /// can do.
    pub fn face_camera(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| n.faces_camera || n.turns_to_camera)
    }

    /// The nif index of rig node `node`.
    fn nif_index(&self, node: usize) -> Option<usize> {
        self.nodes.get(node).map(|n| n.nif)
    }

    /// The rig for these nodes, with parts for [`Nodes::shapes`] by index:
    /// built in its own space for a skinned shape, else in its node's,
    /// playing `clips`.
    pub fn rig(
        self,
        nif: &Nif,
        meshes: Vec<(Part, usize)>,
        clips: &Clips,
        assets: &mut ModelAssets,
    ) -> Option<Rig> {
        let own = self.clip_set(nif, clips)?;
        let looks = (clips.looks.iter())
            .filter_map(|(look, clips)| Some((look.clone(), self.clip_set(nif, clips)?)))
            .collect();
        let meshes = meshes
            .into_iter()
            .filter_map(|(part, i)| {
                let RigShape {
                    shape,
                    node,
                    transform: model,
                    ..
                } = *self.shapes.get(i)?;
                let skinned = nif
                    .get_as::<nif::Shape>(Some(shape))
                    .is_some_and(|s| s.skin.is_some());
                let skin = self.skin(nif, shape, node, &model, &part.mesh, assets);
                // A skin that can't be bound stands as it was modelled.
                let (node, transform) = match skinned {
                    true => (None, bevy_transform(&model)),
                    false => (Some(node), Transform::IDENTITY),
                };
                Some(RigMesh {
                    part,
                    node,
                    skin,
                    transform,
                })
            })
            .collect();
        Some(Rig {
            nodes: self.nodes,
            index: self.index,
            meshes,
            own,
            own_file: clips.idle.is_none(),
            looks,
        })
    }

    /// The clips of one look bound to these nodes; `None` without an
    /// idle one.
    fn clip_set(&self, nif: &Nif, clips: &Clips) -> Option<ClipSet> {
        let moving = (clips.moving.as_ref()).and_then(|(kf, length)| self.clip(kf, *length));
        let idle = match &clips.idle {
            Some((kf, length)) => self.clip(kf, *length)?,
            None => self.own_clip(nif)?,
        };
        let bound = |list: &[(String, Arc<Nif>, f32)]| {
            (list.iter())
                .filter_map(|(ids, kf, length)| Some((ids.clone(), self.clip(kf, *length)?)))
                .collect()
        };
        Some(ClipSet {
            idle,
            moving,
            abilities: bound(&clips.abilities),
            deaths: bound(&clips.deaths),
        })
    }

    /// Binds the mesh of a skinned shape under rig node `node`, at `model`
    /// in the model, to its bones: their nodes and inverse bind poses, with
    /// each vertex's four strongest weights added to the mesh.
    fn skin(
        &self,
        nif: &Nif,
        shape: usize,
        node: usize,
        model: &nif::Transform,
        mesh: &Handle<Mesh>,
        assets: &mut ModelAssets,
    ) -> Option<Skin> {
        let shape = nif.get_as::<nif::Shape>(Some(shape))?;
        let instance = nif.get_as::<nif::SkinInstance>(shape.skin)?;
        let data = nif.get_as::<nif::SkinData>(instance.data)?;
        let joints = instance
            .bones
            .iter()
            .map(|b| self.index.get(&(*b)?).copied())
            .collect::<Option<Vec<_>>>()?;
        if joints.len() != data.bones.len() || joints.len() > 256 {
            return None;
        }
        let mut mesh = assets.meshes.get_mut(mesh)?;
        let n = mesh.count_vertices();
        let mut influences = vec![Vec::new(); n];
        for (j, bone) in data.bones.iter().enumerate() {
            for &(v, w) in &bone.weights {
                if let Some(list) = influences.get_mut(v as usize) {
                    list.push((j as u16, w));
                }
            }
        }
        let (indices, weights): (Vec<[u16; 4]>, Vec<[f32; 4]>) = influences
            .into_iter()
            .map(|mut list| {
                list.sort_by(|a, b| b.1.total_cmp(&a.1));
                list.truncate(4);
                let total: f32 = list.iter().map(|(_, w)| w).sum();
                let (mut i, mut w) = ([0; 4], [0.0; 4]);
                for (k, (j, weight)) in list.into_iter().enumerate() {
                    i[k] = j;
                    w[k] = if total > 0.0 { weight / total } else { 0.0 };
                }
                // A vertex no bone holds follows the first.
                if total <= 0.0 {
                    w[0] = 1.0;
                }
                (i, w)
            })
            .unzip();
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_JOINT_INDEX,
            VertexAttributeValues::Uint16x4(indices),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, weights);
        let poses: Vec<Mat4> = data
            .bones
            .iter()
            .map(|b| bevy_transform(&b.transform).to_matrix())
            .collect();
        // Skins that name a root outside the rig are drawn at their bones.
        let apart = instance.skeleton_root.and_then(|r| {
            let root = *self.index.get(&r)?;
            left_over(model, &data.transform, &self.frames.0.get(&r)?.model)?;
            Some(Apart {
                root,
                node,
                below: affine(&shape.av.transform) * affine(&data.transform),
            })
        });
        Some(Skin {
            bones: joints,
            poses: assets.skins.add(SkinnedMeshInverseBindposes::from(poses)),
            apart,
        })
    }

    /// The keyframes and paths on the model's own nodes, looping as each
    /// controller says; a node with several plays them in its chain's
    /// order, each on top of the last.
    fn own_clip(&self, nif: &Nif) -> Option<Clip> {
        let channels: Vec<Channel> = self
            .index
            .iter()
            .flat_map(|(&i, &node)| {
                let av = nif.get(Some(i)).and_then(Object::scene);
                let chain = av.map(|av| controllers(nif, av.controller));
                chain.into_iter().flatten().filter_map(move |c| {
                    let keys = match c.kind {
                        ControllerKind::Keyframe => {
                            Moves::Keys(nif.get_as::<Keyframes>(c.data)?.clone())
                        }
                        ControllerKind::Path(settings) => Moves::Path(nif::Path::new(
                            settings,
                            nif.get_as::<Keys<[f32; 3]>>(settings.positions)?.clone(),
                            nif.get_as::<Keys<f32>>(c.data)?.clone(),
                        )),
                        _ => return None,
                    };
                    Some(Channel {
                        node,
                        controller: c.clone(),
                        keys,
                        hold: None,
                    })
                })
            })
            .collect();
        let length = channels
            .iter()
            .map(|c| c.controller.stop - c.controller.start)
            .fold(0.0, f32::max);
        // A node that faces the camera moves with it, even in a model
        // that's otherwise still.
        (!channels.is_empty() || self.face_camera()).then_some(Clip {
            channels,
            speed: 1.0,
            length,
        })
    }

    /// Binds a `.kf` sequence's controllers to the nodes they name, timed so
    /// that one play from its `start` to `end` text keys takes `length`
    /// seconds.
    fn clip(&self, kf: &Nif, length: f32) -> Option<Clip> {
        let sequence = kf
            .roots
            .iter()
            .find_map(|&r| kf.get_as::<nif::Sequence>(r))?;
        // The first of a name wins, as for [`Nodes::points`].
        let mut by_name: HashMap<&str, usize> = HashMap::new();
        for (i, n) in self.nodes.iter().enumerate() {
            by_name.entry(n.name.as_str()).or_insert(i);
        }
        let channels: Vec<Channel> = sequence
            .blocks
            .iter()
            .filter_map(|b| {
                let node = *by_name.get(b.target.as_str())?;
                let controller = kf.get_as::<Controller>(b.controller)?;
                if controller.kind != ControllerKind::Keyframe {
                    return None;
                }
                let keys = kf.get_as::<Keyframes>(controller.data)?;
                let hold = (b.target == sequence.accumulation_root).then(|| {
                    keys.translation
                        .sample(controller.start)
                        .unwrap_or(self.nodes[node].rest.translation)
                });
                Some(Channel {
                    node,
                    controller: controller.clone(),
                    keys: Moves::Keys(keys.clone()),
                    hold,
                })
            })
            .collect();
        if channels.is_empty() {
            return None;
        }
        let keys = kf.get_as::<nif::TextKeys>(sequence.text_keys);
        // Some files pad the key's text with a trailing space.
        let time = |text: &str| {
            let key = keys?.keys.iter().find(|k| k.text.trim() == text);
            key.map(|k| k.time)
        };
        let span = match (time("start"), time("end")) {
            (Some(start), Some(end)) if end > start => end - start,
            _ => (channels.iter())
                .map(|c| c.controller.stop - c.controller.start)
                .fold(0.0, f32::max),
        };
        Some(Clip {
            channels,
            speed: if length > 0.0 && span > 0.0 {
                span / length
            } else {
                1.0
            },
            length,
        })
    }
}

impl Rig {
    /// Its meshes' parts, in the order [`Rig::spawn`] takes their materials.
    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        self.meshes.iter().map(|m| &m.part)
    }

    /// The node a nif object index is, if it's one of the rig's.
    pub fn joint(&self, nif_index: usize) -> Option<usize> {
        self.index.get(&nif_index).copied()
    }

    /// Spawns its nodes and meshes under `root`, each mesh with its own of
    /// `materials`, returning the nodes' entities.
    pub fn spawn(
        self: &Arc<Rig>,
        commands: &mut Commands,
        root: Entity,
        offset: f32,
        materials: Vec<PartMaterial>,
    ) -> Vec<Entity> {
        let mut joints: Vec<Entity> = Vec::with_capacity(self.nodes.len());
        for (i, node) in self.nodes.iter().enumerate() {
            let parent = node.parent.map_or(root, |p| joints[p]);
            let transform = bevy_transform(&self.pose(i, offset));
            let id = commands
                .spawn((
                    Name::new(node.name.clone()),
                    transform,
                    Visibility::default(),
                    ChildOf(parent),
                ))
                .id();
            if node.faces_camera {
                commands.entity(id).insert(FacesCamera);
            }
            if node.turns_to_camera {
                commands.entity(id).insert(TurnsToCamera);
            }
            joints.push(id);
        }
        for (mesh, material) in self.meshes.iter().zip(materials) {
            let parent = mesh.node.map_or(root, |n| joints[n]);
            let mut child = commands.spawn((mesh.transform, ChildOf(parent)));
            mesh.part.draw(&mut child, &material);
            if let Some(animation) = &mesh.part.animation {
                child.insert(Animated::new(animation.clone(), offset, material));
            }
            let Some(skin) = &mesh.skin else { continue };
            let bones: Vec<Entity> = skin.bones.iter().map(|&b| joints[b]).collect();
            let Some(apart) = &skin.apart else {
                child.insert(SkinnedMesh {
                    inverse_bindposes: skin.poses.clone(),
                    joints: bones,
                });
                continue;
            };
            // The mesh follows stand-ins for its bones, which
            // [`carry_skins`] places; with no transform of their own, they
            // aren't placed by their parent.
            let child = child.id();
            let stand_ins: Vec<Entity> = bones
                .iter()
                .map(|_| {
                    commands
                        .spawn((GlobalTransform::default(), ChildOf(root)))
                        .id()
                })
                .collect();
            commands.entity(child).insert((
                SkinnedMesh {
                    inverse_bindposes: skin.poses.clone(),
                    joints: stand_ins.clone(),
                },
                Carried {
                    root: joints[apart.root],
                    node: joints[apart.node],
                    below: apart.below,
                    bones,
                    stand_ins,
                },
            ));
        }
        commands.entity(root).insert(Playing {
            rig: self.clone(),
            joints: joints.clone(),
            time: offset,
            moving: None,
            once: None,
            rate: 1.0,
            phase: None,
            real: false,
            held: false,
            look: None,
            turned: Vec::new(),
        });
        joints
    }

    /// Node `i`'s transform below its parent, `t` seconds into idling.
    fn pose(&self, i: usize, t: f32) -> nif::Transform {
        let idle = &self.own.idle;
        let channels = idle.channels.iter().filter(|c| c.node == i);
        pose(channels, self.nodes[i].rest, t * idle.speed, None)
    }
}

impl Channel {
    fn pose(&self, rest: &nif::Transform, time: f32, phase: Option<f32>) -> nif::Transform {
        let mut t = self
            .keys
            .apply(rest, key_time(&self.controller, time, phase));
        if let Some(hold) = self.hold {
            t.translation = hold;
        }
        t
    }
}

/// A node's channels played in turn on its rest pose.
fn pose<'a>(
    channels: impl IntoIterator<Item = &'a Channel>,
    rest: nif::Transform,
    t: f32,
    phase: Option<f32>,
) -> nif::Transform {
    channels
        .into_iter()
        .fold(rest, |pose, c| c.pose(&pose, t, phase))
}

/// A skinned mesh drawn away from its bones, on the mesh.
#[derive(Component)]
pub struct Carried {
    root: Entity,
    node: Entity,
    below: Affine3A,
    bones: Vec<Entity>,
    /// What the mesh is bound to instead of each bone.
    stand_ins: Vec<Entity>,
}

/// Puts the stand-ins for each [`Carried`] mesh's bones where its bones
/// are, carried from its skeleton's root to where the mesh itself is. Runs
/// once transforms are propagated.
pub fn carry_skins(skins: Query<&Carried>, mut places: Query<&mut GlobalTransform>) {
    for skin in &skins {
        let (Ok(node), Ok(root)) = (places.get(skin.node), places.get(skin.root)) else {
            continue;
        };
        let carry = node.affine() * skin.below * root.affine().inverse();
        for (&bone, &stand_in) in skin.bones.iter().zip(&skin.stand_ins) {
            let Ok(bone) = places.get(bone).map(|b| b.affine()) else {
                continue;
            };
            if let Ok(mut place) = places.get_mut(stand_in) {
                *place = GlobalTransform::from(carry * bone);
            }
        }
    }
}

/// Squashes `transform` onto the one axis `pose` has left, where a path has
/// it travelling straight up or down; such a rotation has no Bevy rotation.
fn squash(transform: &mut Transform, pose: &nif::Transform) {
    let column = |c| column(&pose.rotation, c);
    if column(0).dot(column(1).cross(column(2))).abs() > 1e-6 {
        return;
    }
    let Some(kept) = (0..3).max_by(|&a, &b| column(a).length().total_cmp(&column(b).length()))
    else {
        return;
    };
    let along = column(kept);
    let mut local = [0.0; 3];
    local[kept] = 1.0;
    let local = world(local[0], local[1], local[2]);
    transform.rotation = Quat::from_rotation_arc(local, along.normalize_or(local));
    // Not quite zero, which would leave the node's children with no
    // inverse.
    transform.scale = (local.abs() * (along.length() - 1e-4) + Vec3::splat(1e-4)) * pose.scale;
}

/// Plays a rig's animation on the node entities spawned for it.
#[derive(Component)]
pub struct Playing {
    rig: Arc<Rig>,
    joints: Vec<Entity>,
    /// Into the current animation, in seconds, or world units moved while
    /// moving.
    time: f32,
    /// Speed in world units a second while moving.
    moving: Option<f32>,
    /// An animation it's playing once instead.
    once: Option<Once>,
    /// Seconds of animation per second played.
    rate: f32,
    /// Replaces its controllers' own phases, as [`key_time`] takes it.
    phase: Option<f32>,
    /// It plays on the wall clock rather than the game's.
    real: bool,
    /// It's dead with no death of its own to play, so holds whatever it
    /// was showing.
    held: bool,
    /// The look it plays the animations of, as an index into
    /// [`Rig::looks`]; `None` for its plain look.
    look: Option<usize>,
    /// Nodes turned about the model's up by radians, counter-clockwise
    /// seen from above, on top of their animation: its turrets.
    turned: Vec<(usize, f32)>,
}

struct Once {
    clip: OnceClip,
    /// Seconds into it.
    time: f32,
}

impl Once {
    /// `clip` from its start.
    fn start(clip: OnceClip) -> Once {
        Once { clip, time: 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum OnceClip {
    /// Index into [`ClipSet::abilities`].
    Ability(usize),
    /// Index into [`ClipSet::deaths`].
    Death(usize),
}

impl ClipSet {
    fn once(&self, clip: OnceClip) -> &Clip {
        match clip {
            OnceClip::Ability(i) => &self.abilities[i].1,
            OnceClip::Death(i) => &self.deaths[i].1,
        }
    }

    /// The ids of what `clip` plays.
    fn ids(&self, clip: OnceClip) -> &str {
        match clip {
            OnceClip::Ability(i) => &self.abilities[i].0,
            OnceClip::Death(i) => &self.deaths[i].0,
        }
    }

    /// What plays the animation of this kind and these ids here.
    fn find(&self, like: OnceClip, ids: &str) -> Option<OnceClip> {
        match like {
            OnceClip::Ability(_) => self.ability(ids),
            OnceClip::Death(_) => self.death(ids),
        }
    }

    /// What plays the ability animation with these ids.
    fn ability(&self, ids: &str) -> Option<OnceClip> {
        named(&self.abilities, ids).map(OnceClip::Ability)
    }

    /// What plays the death with these ids.
    fn death(&self, ids: &str) -> Option<OnceClip> {
        named(&self.deaths, ids).map(OnceClip::Death)
    }
}

/// Where the clip with these ids is in `list`.
fn named(list: &[(String, Clip)], ids: &str) -> Option<usize> {
    list.iter().position(|(a, _)| a.eq_ignore_ascii_case(ids))
}

/// What `rig` plays in the look at `look`, as [`Playing::look`] has it.
fn set_of(rig: &Rig, look: Option<usize>) -> &ClipSet {
    look.map_or(&rig.own, |i| &rig.looks[i].1)
}

impl Playing {
    /// Plays its own file's animation at `rate` from `start` on, reading
    /// keys with `phase` as [`key_time`] takes it, on the wall clock if
    /// `real`; clips keep their own pace.
    pub(crate) fn set_clock(&mut self, rate: f32, start: f32, phase: Option<f32>, real: bool) {
        self.rate = rate;
        self.real = real;
        if self.rig.own_file {
            (self.time, self.phase) = (start, phase);
        }
    }

    /// Plays the ability animation with these ids once from the start,
    /// unless it's dying or has none. True if it started.
    pub fn use_ability(&mut self, ids: &str) -> bool {
        let Some(clip) = set_of(&self.rig, self.look).ability(ids) else {
            return false;
        };
        if self.dying() || self.held {
            return false;
        }
        self.once = Some(Once::start(clip));
        true
    }

    /// Plays the death with these ids, from `into` seconds into it, and
    /// stays at its end; without one it can play, it stops where it is.
    pub fn die(&mut self, ids: Option<&str>, into: f32) {
        if self.dying() || self.held {
            return;
        }
        let set = set_of(&self.rig, self.look);
        match ids.and_then(|ids| set.death(ids)) {
            Some(clip) => self.once = Some(Once { clip, time: into }),
            None => self.held = true,
        }
    }

    /// Back from its death to idling, for one that's been replaced.
    pub fn revive(&mut self) {
        if self.dying() || self.held {
            (self.once, self.moving) = (None, None);
            self.time = 0.0;
            self.held = false;
        }
    }

    /// Whether it's playing something once rather than idling or moving.
    pub fn busy(&self) -> bool {
        self.once.is_some()
    }

    /// Seconds one play of its idle animation takes.
    pub(crate) fn idle_length(&self) -> f32 {
        set_of(&self.rig, self.look).idle.length
    }

    /// Plays the animations of the look with these ids from now on, its
    /// plain one's for `None` or a look without its own: what it was
    /// playing starts over from the new set.
    pub fn set_look(&mut self, look: Option<&str>) {
        let look =
            look.and_then(|l| (self.rig.looks.iter()).position(|(a, _)| a.eq_ignore_ascii_case(l)));
        // The dead keep the look they fell in.
        if look == self.look || self.held || self.dying() {
            return;
        }
        let (from, to) = (set_of(&self.rig, self.look), set_of(&self.rig, look));
        let once = (self.once.as_ref()).and_then(|o| to.find(o.clip, from.ids(o.clip)));
        self.once = once.map(Once::start);
        self.time = 0.0;
        self.look = look;
    }

    fn dying(&self) -> bool {
        matches!(&self.once, Some(o) if matches!(o.clip, OnceClip::Death(_)))
    }

    /// Turns its node named `name`, if it has one, `yaw` radians from
    /// where it's modelled about the model's up, counter-clockwise seen
    /// from above.
    pub fn turn(&mut self, name: &str, yaw: f32) {
        let nodes = &self.rig.nodes;
        let Some(node) = nodes.iter().position(|n| n.name.eq_ignore_ascii_case(name)) else {
            return;
        };
        match self.turned.iter_mut().find(|(n, _)| *n == node) {
            Some(turned) => turned.1 = yaw,
            None => self.turned.push((node, yaw)),
        }
    }

    /// Switches between idling and moving at `speed`, for rigs with a
    /// moving animation.
    pub fn set_moving(&mut self, speed: Option<f32>) {
        if self.held {
            return;
        }
        let speed = speed.filter(|_| set_of(&self.rig, self.look).moving.is_some());
        if speed.is_some() != self.moving.is_some() {
            self.time = 0.0;
        }
        self.moving = speed;
    }
}

pub fn play(
    time: Res<Time>,
    real: Res<Time<Real>>,
    mut rigs: Query<(&mut Playing, Has<crate::portrait::Sitting>)>,
    mut transforms: Query<&mut Transform>,
) {
    for (mut p, sitting) in &mut rigs {
        let p = &mut *p;
        // A portrait's sitter carries on while the game is paused.
        let dt = match sitting {
            true => real.delta_secs(),
            false if p.real => real.delta_secs() * p.rate,
            false => time.delta_secs() * p.rate,
        };
        let set = set_of(&p.rig, p.look);
        if let Some(once) = p.once.as_mut().filter(|_| !p.held) {
            once.time += dt;
            let ended = once.time >= set.once(once.clip).length;
            if ended && matches!(once.clip, OnceClip::Ability(_)) {
                p.once = None;
            }
        }
        let (clip, time) = match &p.once {
            Some(once) => {
                let clip = set.once(once.clip);
                // Short of the end, which looping clips would wrap around.
                (clip, once.time.min(clip.length * 0.999))
            }
            None => {
                if !p.held {
                    p.time += dt * p.moving.unwrap_or(1.0);
                }
                let clip = match (&set.moving, p.moving) {
                    (Some(clip), Some(_)) => clip,
                    _ => &set.idle,
                };
                (clip, p.time)
            }
        };
        let t = time * clip.speed;
        // Each node's channels are next to each other.
        for channels in clip.channels.chunk_by(|a, b| a.node == b.node) {
            let node = channels[0].node;
            let pose = pose(channels, p.rig.nodes[node].rest, t, p.phase);
            if let Ok(mut transform) = transforms.get_mut(p.joints[node]) {
                *transform = bevy_transform(&pose);
                if channels.iter().any(|c| matches!(c.keys, Moves::Path(_))) {
                    squash(&mut transform, &pose);
                }
            }
        }
        let posed = |node: usize| {
            let channels = clip.channels.iter().filter(|c| c.node == node);
            bevy_transform(&pose(channels, p.rig.nodes[node].rest, t, p.phase))
        };
        for &(node, yaw) in &p.turned {
            // The model's up as the node's parent has it.
            let mut above = Quat::IDENTITY;
            let mut parent = p.rig.nodes[node].parent;
            while let Some(n) = parent {
                above = posed(n).rotation * above;
                parent = p.rig.nodes[n].parent;
            }
            let up = above.inverse() * Vec3::Y;
            if let Ok(mut transform) = transforms.get_mut(p.joints[node]) {
                *transform = posed(node);
                transform.rotation = Quat::from_axis_angle(up, yaw) * transform.rotation;
            }
        }
    }
}

/// A node turned square-on to the world's camera every frame.
#[derive(Component)]
pub struct FacesCamera;

/// A node turned every frame about its parent's up axis towards where the
/// world's camera is.
#[derive(Component)]
pub struct TurnsToCamera;

/// Turns every [`TurnsToCamera`] node about its parent's game y axis so
/// that its game z axis points at the camera's position as seen across
/// that axis. Each is aimed from where it stands, by where its parent was
/// last frame.
pub fn turn_to_camera(
    cameras: Query<&Transform, With<crate::camera::RtsCamera>>,
    mut nodes: Query<(&mut Transform, &ChildOf), (With<TurnsToCamera>, NotCamera)>,
    parents: Query<&GlobalTransform>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    for (mut transform, parent) in &mut nodes {
        let Ok(above) = parents.get(parent.parent()) else {
            continue;
        };
        let seen = above
            .affine()
            .inverse()
            .transform_point3(camera.translation);
        // Game y is Bevy's -z, so its x–z plane is Bevy's x–y.
        let d = seen - transform.translation;
        if d.x == 0.0 && d.y == 0.0 {
            continue;
        }
        transform.rotation = Quat::from_rotation_z((-d.x).atan2(d.y));
    }
}

/// What [`face_camera`] reads of a node and the nodes above it.
type Above = (
    &'static Transform,
    Option<&'static ChildOf>,
    Has<FacesCamera>,
);

/// What [`face_camera`] turns.
type Facing = (Entity, &'static mut Transform);

type NotCamera = Without<crate::camera::RtsCamera>;

/// Turns every [`FacesCamera`] node so that, in the world, its own z axis
/// points back at the viewer, its y along the camera's up and its x to the
/// right: the same turn for all of them, from the camera's direction alone.
/// Runs once the frame's animation and following are done, before
/// transforms are propagated.
#[allow(clippy::type_complexity)]
pub fn face_camera(
    cameras: Query<&Transform, With<crate::camera::RtsCamera>>,
    mut nodes: ParamSet<(
        Query<Above, NotCamera>,
        Query<Facing, (With<FacesCamera>, NotCamera)>,
    )>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    // The node's game axes as Bevy's: x stays, z is Bevy's y, -y its z.
    let facing = camera.rotation * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let ids: Vec<Entity> = nodes.p1().iter().map(|(e, _)| e).collect();
    let above = nodes.p0();
    let turns: Vec<(Entity, Quat)> = ids
        .into_iter()
        .map(|e| {
            // How everything above it turns it, up to a node that faces
            // the camera itself.
            let mut parents = Quat::IDENTITY;
            let mut at = above
                .get(e)
                .ok()
                .and_then(|(_, p, _)| p)
                .map(ChildOf::parent);
            while let Some((transform, parent, faces)) = at.and_then(|p| above.get(p).ok()) {
                if faces {
                    parents = facing * parents;
                    break;
                }
                parents = transform.rotation * parents;
                at = parent.map(ChildOf::parent);
            }
            (e, parents.inverse() * facing)
        })
        .collect();
    let mut nodes = nodes.p1();
    for (e, turn) in turns {
        if let Ok((_, mut transform)) = nodes.get_mut(e) {
            transform.rotation = turn;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nif::{Interpolation, Key, PathSettings, SceneObject};
    use std::f32::consts::FRAC_PI_2;

    fn node(name: &str, controller: nif::Ref, children: Vec<nif::Ref>) -> Object {
        Object::Node(nif::Node {
            av: SceneObject {
                name: name.into(),
                extra_data: Vec::new(),
                controller,
                flags: 0,
                transform: nif::Transform::IDENTITY,
                properties: Vec::new(),
            },
            children,
            billboard: None,
        })
    }

    fn linear<T>(keys: &[(f32, T)]) -> Keys<T>
    where
        T: Copy,
    {
        Keys {
            interpolation: Interpolation::Linear,
            keys: keys
                .iter()
                .map(|&(time, value)| Key {
                    time,
                    value,
                    tangents: None,
                })
                .collect(),
        }
    }

    /// A streamer node moved 4 along the game's +x over its path's first
    /// second, the path followed by `axis` with `flags`, and after it in
    /// its chain, with `scale`, keyframes doubling its size.
    fn path_model(flags: u16, axis: i16, scale: bool) -> Nif {
        let timing = |next, data| Controller {
            kind: ControllerKind::Keyframe,
            modifier: String::new(),
            next,
            flags: 0x28,
            frequency: 1.0,
            phase: 0.0,
            start: 0.0,
            stop: 2.0,
            target: Some(1),
            data,
        };
        Nif {
            objects: vec![
                node("root", None, vec![Some(1)]),
                node("streamer", Some(2), Vec::new()),
                Object::Controller(Controller {
                    kind: ControllerKind::Path(PathSettings {
                        flags,
                        bank_direction: 1,
                        max_bank: 0.5,
                        smoothing: 0.02,
                        follow_axis: axis,
                        positions: Some(3),
                    }),
                    ..timing(scale.then_some(5), Some(4))
                }),
                Object::Positions(linear(&[(0.0, [0.0; 3]), (1.0, [4.0, 0.0, 0.0])])),
                Object::Floats(linear(&[(0.0, 0.0), (2.0, 1.0)])),
                Object::Controller(timing(None, Some(6))),
                Object::Keyframes(Keyframes {
                    scale: linear(&[(0.0, 2.0)]),
                    ..Default::default()
                }),
            ],
            roots: vec![Some(0)],
            incomplete: None,
        }
    }

    /// The streamer's pose `t` seconds in.
    fn streamer_pose(nif: &Nif, t: f32) -> nif::Transform {
        let nodes = Nodes::new(nif);
        let clip = nodes.own_clip(nif).expect("a path alone makes a clip");
        assert_eq!(clip.length, 2.0);
        let streamer = nodes.index[&1];
        let channels = clip.channels.iter().filter(|c| c.node == streamer);
        pose(channels, nif::Transform::IDENTITY, t, None)
    }

    #[test]
    fn plays_paths_on_their_own() {
        let nif = path_model(0x32, 2, false);
        assert_eq!(streamer_pose(&nif, 0.5).translation, [1.0, 0.0, 0.0]);
        let t = streamer_pose(&nif, 1.0);
        assert_eq!(t.translation, [2.0, 0.0, 0.0]);
        // Facing along +x.
        assert_eq!(t.rotation.map(|r| r[2]), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn plays_keyframes_after_paths() {
        let t = streamer_pose(&path_model(0x32, 2, true), 1.0);
        assert_eq!((t.translation, t.scale), ([2.0, 0.0, 0.0], 2.0));
    }

    #[test]
    fn turns_flipped_x_followers_in_bevy() {
        // The lily fish's flags: its -x leads, its z stays up.
        let t = bevy_transform(&streamer_pose(&path_model(0x70, 0, false), 1.0));
        assert!((t.rotation * Vec3::X).distance(Vec3::NEG_X) < 1e-4);
        assert!((t.rotation * Vec3::Y).distance(Vec3::Y) < 1e-4);
    }

    #[test]
    fn squashes_nodes_onto_their_line() {
        // Only the z axis left, along the game's +x.
        let pose = nif::Transform {
            rotation: [[0.0, 0.0, 1.0], [0.0; 3], [0.0; 3]],
            ..nif::Transform::IDENTITY
        };
        let mut t = bevy_transform(&pose);
        squash(&mut t, &pose);
        let onto = |v: Vec3| t.transform_point(v);
        // The game's z is Bevy's y, and lands on the game's x, Bevy's x.
        assert!(onto(Vec3::Y).distance(Vec3::X) < 1e-3);
        assert!(onto(Vec3::X).length() < 1e-3 && onto(Vec3::Z).length() < 1e-3);
        let turned = nif::Transform::IDENTITY;
        let mut t = bevy_transform(&turned);
        squash(&mut t, &turned);
        assert_eq!(t, bevy_transform(&turned));
    }

    fn rig_node(name: &str, parent: Option<usize>, at: [f32; 3]) -> RigNode {
        RigNode {
            nif: 0,
            name: name.into(),
            parent,
            rest: nif::Transform {
                translation: at,
                ..nif::Transform::IDENTITY
            },
            faces_camera: false,
            turns_to_camera: false,
        }
    }

    #[test]
    fn skins_are_apart_from_their_bones_only_by_what_is_left_over() {
        let at = |translation: [f32; 3]| nif::Transform {
            translation,
            ..nif::Transform::IDENTITY
        };
        // Bound where it is: the skin's transform undoes the mesh's place.
        let (shape, skin) = (at([1.0, 2.0, 3.0]), at([-1.0, -2.0, -3.0]));
        assert_eq!(left_over(&shape, &skin, &nif::Transform::IDENTITY), None);
        // An owl modelled 10 up, bound at its bones.
        let up = at([0.0, 0.0, 10.0]);
        let left = left_over(&up, &nif::Transform::IDENTITY, &nif::Transform::IDENTITY);
        assert_eq!(left.map(|t| t.translation), Some([0.0, 0.0, 10.0]));
        // Measured from the skeleton's root, wherever that is.
        assert_eq!(left_over(&up, &nif::Transform::IDENTITY, &up), None);
    }

    #[test]
    fn nodes_facing_the_camera_turn_to_it_whatever_is_above_them() {
        let mut world = World::new();
        let camera = Transform::from_xyz(0.0, 50.0, 50.0).looking_at(Vec3::ZERO, Vec3::Y);
        world.spawn((camera, crate::camera::RtsCamera::new(Vec3::ZERO)));
        // A model turned about its up and tilted, its node 2 along x.
        let turned = Quat::from_rotation_y(1.0) * Quat::from_rotation_x(0.3);
        let root = world.spawn(Transform::from_rotation(turned)).id();
        let start = Transform::from_xyz(2.0, 0.0, 0.0).with_rotation(Quat::from_rotation_z(0.7));
        let node = world.spawn((start, FacesCamera, ChildOf(root))).id();
        world.run_system_once(face_camera).expect("runs");
        let local = *world.get::<Transform>(node).expect("node");
        assert_eq!(local.translation, start.translation);
        // In the world its game z (Bevy's y) points at the viewer, its game
        // y (Bevy's -z) up the screen and its x to the right.
        let rotation = turned * local.rotation;
        let close = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-5), "{a} vs {b}");
        close(rotation * Vec3::Y, camera.back().into());
        close(rotation * Vec3::NEG_Z, camera.up().into());
        close(rotation * Vec3::X, camera.right().into());
    }

    #[test]
    fn nodes_turning_to_the_camera_turn_only_about_their_parents_up() {
        let mut world = World::new();
        let camera = Transform::from_xyz(30.0, 50.0, 40.0).looking_at(Vec3::ZERO, Vec3::Y);
        world.spawn((camera, crate::camera::RtsCamera::new(Vec3::ZERO)));
        // A parent lying in the world as models do: its game y is Bevy's -z.
        let parent = Transform::from_xyz(2.0, 0.0, 0.0);
        let root = world.spawn((parent, GlobalTransform::from(parent))).id();
        let start = Transform::from_xyz(0.0, 0.0, 1.0).with_rotation(Quat::from_rotation_x(0.4));
        let node = world.spawn((start, TurnsToCamera, ChildOf(root))).id();
        world.run_system_once(turn_to_camera).expect("runs");
        let local = *world.get::<Transform>(node).expect("node");
        let close = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-5), "{a} vs {b}");
        // Its game y (Bevy's -z) is left where its parent's is.
        close(local.rotation * Vec3::NEG_Z, Vec3::NEG_Z);
        // Its game z (Bevy's y) points at the camera across that axis.
        let to = camera.translation - parent.translation - start.translation;
        close(
            local.rotation * Vec3::Y,
            Vec3::new(to.x, to.y, 0.0).normalize(),
        );
    }

    #[test]
    fn carried_skins_follow_their_bones_from_where_the_mesh_is() {
        let mut world = World::new();
        let at = |v: Vec3| GlobalTransform::from(Transform::from_translation(v));
        // The whole model stands at x = 100; the mesh's node is 10 above
        // the skeleton's root and a bone is 2 ahead of it.
        let root = world.spawn(at(Vec3::new(100.0, 0.0, 0.0))).id();
        let node = world.spawn(at(Vec3::new(100.0, 10.0, 0.0))).id();
        let bone = world.spawn(at(Vec3::new(100.0, 0.0, 2.0))).id();
        let stand_in = world.spawn(GlobalTransform::default()).id();
        world.spawn(Carried {
            root,
            node,
            below: Affine3A::IDENTITY,
            bones: vec![bone],
            stand_ins: vec![stand_in],
        });
        world.run_system_once(carry_skins).expect("runs");
        let placed = world.get::<GlobalTransform>(stand_in).expect("placed");
        assert!(
            placed
                .translation()
                .abs_diff_eq(Vec3::new(100.0, 10.0, 2.0), 1e-5)
        );
    }

    #[test]
    fn a_new_look_starts_what_was_playing_over_from_its_own_set() {
        let clip = |length| Clip {
            channels: Vec::new(),
            speed: 1.0,
            length,
        };
        let set = |attack| ClipSet {
            idle: clip(3.0),
            moving: None,
            abilities: vec![("attack1".into(), clip(attack))],
            deaths: Vec::new(),
        };
        let rig = Rig {
            nodes: Vec::new(),
            index: HashMap::new(),
            meshes: Vec::new(),
            own: set(1.0),
            own_file: false,
            looks: vec![("kneel".into(), set(0.5))],
        };
        let mut p = Playing {
            rig: Arc::new(rig),
            joints: Vec::new(),
            time: 2.0,
            moving: None,
            once: None,
            rate: 1.0,
            phase: None,
            real: false,
            held: false,
            look: None,
            turned: Vec::new(),
        };
        p.use_ability("attack1");
        p.once.as_mut().unwrap().time = 0.4;
        p.set_look(Some("KNEEL"));
        assert_eq!(p.look, Some(0));
        assert_eq!(p.once.as_ref().map(|o| o.time), Some(0.0));
        assert_eq!(
            set_of(&p.rig, p.look)
                .once(p.once.as_ref().unwrap().clip)
                .length,
            0.5
        );
        // A look without its own set plays the plain one's.
        p.set_look(Some("prone"));
        assert_eq!((p.look, p.time), (None, 0.0));
    }

    #[test]
    fn turrets_turn_about_the_models_up_whatever_their_parents_lean() {
        let idle = Clip {
            channels: Vec::new(),
            speed: 1.0,
            length: 1.0,
        };
        let mut root = rig_node("Scene Root", None, [0.0; 3]);
        // Leaning over, as a node modelled on its side is.
        root.rest.rotation = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        let rig = Rig {
            nodes: vec![root, rig_node("Turret", Some(0), [0.0, 0.0, 1.0])],
            index: HashMap::new(),
            meshes: Vec::new(),
            own: ClipSet {
                idle,
                moving: None,
                abilities: Vec::new(),
                deaths: Vec::new(),
            },
            own_file: false,
            looks: Vec::new(),
        };
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Time<Real>>();
        let joints: Vec<Entity> = (rig.nodes.iter())
            .map(|n| world.spawn(bevy_transform(&n.rest)).id())
            .collect();
        let mut p = Playing {
            rig: Arc::new(rig),
            joints: joints.clone(),
            time: 0.0,
            moving: None,
            once: None,
            rate: 1.0,
            phase: None,
            real: false,
            held: false,
            look: None,
            turned: Vec::new(),
        };
        p.turn("turret", FRAC_PI_2);
        world.spawn(p);
        world.run_system_once(play).expect("runs");
        let rotation = |e: Entity| world.get::<Transform>(e).expect("posed").rotation;
        let lean = rotation(joints[0]);
        let turned = lean * rotation(joints[1]);
        // The game's counter-clockwise from above is Bevy's about +y.
        let want = Quat::from_rotation_y(FRAC_PI_2) * lean;
        assert!(turned.abs_diff_eq(want, 1e-5));
    }

    #[test]
    fn clips_move_the_first_node_of_a_name() {
        let nodes = Nodes {
            nodes: vec![
                rig_node("Scene Root", None, [0.0; 3]),
                rig_node("Gun", Some(0), [0.0; 3]),
                rig_node("Gun", Some(1), [0.0; 3]),
            ],
            index: HashMap::new(),
            shapes: Vec::new(),
            frames: Frames::default(),
        };
        let kf = Nif {
            objects: vec![
                Object::Sequence(nif::Sequence {
                    name: "idle".into(),
                    accumulation_root: String::new(),
                    text_keys: None,
                    blocks: vec![nif::ControlledBlock {
                        target: "Gun".into(),
                        controller: Some(1),
                    }],
                }),
                Object::Controller(Controller {
                    kind: ControllerKind::Keyframe,
                    modifier: String::new(),
                    next: None,
                    flags: 8,
                    frequency: 1.0,
                    phase: 0.0,
                    start: 0.0,
                    stop: 1.0,
                    target: None,
                    data: Some(2),
                }),
                Object::Keyframes(Keyframes::default()),
            ],
            roots: vec![Some(0)],
            incomplete: None,
        };
        let clip = nodes.clip(&kf, 1.0).expect("a clip");
        assert_eq!(
            clip.channels.iter().map(|c| c.node).collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn points_are_found_first_from_the_top_with_the_top_as_base() {
        let nodes = Nodes {
            nodes: vec![
                rig_node("Scene Root", None, [0.0, 0.0, 1.0]),
                rig_node("Gun", Some(0), [2.0, 0.0, 0.0]),
                rig_node("base", Some(1), [0.0, 3.0, 0.0]),
                rig_node("Gun", Some(0), [9.0, 0.0, 0.0]),
            ],
            index: HashMap::new(),
            shapes: Vec::new(),
            frames: Frames::default(),
        };
        let points = nodes.points();
        let at = |name: &str| points.get(name).map(|t| t.translation);
        assert_eq!(at("Scene Root"), Some([0.0; 3]));
        assert_eq!(at("base"), Some([0.0, 0.0, 1.0]));
        assert_eq!(at("Gun"), Some([2.0, 0.0, 1.0]));
        assert_eq!(at("gun"), None);
    }
}
