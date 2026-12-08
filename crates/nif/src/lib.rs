//! Reader for the `.nif` model files of Axis & Allies (2004).
//!
//! A model is a list of objects (scene nodes, triangle meshes, textures,
//! render properties, animation data) that refer to each other by index; the
//! scene graph hangs off the root objects listed at the end of the file.
//! An animation (`.kf`) file is laid out the same, with a sequence as its
//! root.
//! Nearly all of the game's models are version 10.1.0.0, a few 10.0.1.0 or
//! NetImmerse 4.2.2.0; all are laid out little-endian:
//!
//! ```text
//! header   text line "Gamebryo File Format, Version 10.1.0.0\n",
//!          u32 version (0x0A010000), u32 user version (not in 10.0.1.0),
//!          u32 object count,
//!          u16 type count, type names (u32 length + bytes),
//!          u16 type index per object, u32 group count + u32 groups
//!          [4.2.2.0: no user version and nothing after the count]
//! objects  per object: u32 zero [4.2.2.0: its type name], then its fields;
//!          no sizes are stored, so every type before the last one read
//!          must be understood
//! footer   u32 root count, i32 roots (object indices; -1 = none)
//! ```
//!
//! Strings are a u32 length and Latin-1 bytes, booleans one byte. See
//! [`Nif::incomplete`] for types the reader does not know.

use std::fmt;

mod animation;
mod objects;
mod read;

pub use animation::*;
pub use objects::*;

const VERSION: u32 = 0x0A01_0000;
const OLD_VERSION: u32 = 0x0A00_0100;
const NETIMMERSE_VERSION: u32 = 0x0402_0200;

/// The bits of an object's type index that pick its type. The top bit is no
/// part of the index, and none of the game's files set it.
const TYPE_INDEX_MASK: u16 = 0x7fff;

/// How many times over a walk of the scene graph may visit each object.
/// Shared children make the graph a DAG that a corrupt file can make
/// exponentially wide; real models visit each object about once.
const VISITS_PER_OBJECT: usize = 64;

/// How many levels below its root a walk of the scene graph goes, so a
/// corrupt file can't nest nodes deep enough to overflow the stack. The
/// game's models nest 11 deep at most.
const MAX_SCENE_DEPTH: usize = 64;

#[derive(Debug)]
pub enum Error {
    NotNif,
    /// A version this reader doesn't know: the header's number, not its
    /// text.
    UnsupportedVersion {
        version: u32,
    },
    Corrupt(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotNif => write!(f, "not a model file"),
            Error::UnsupportedVersion { version } => {
                let [a, b, c, d] = version.to_be_bytes();
                write!(f, "unsupported model version \"{a}.{b}.{c}.{d}\"")
            }
            Error::Corrupt(s) => write!(f, "corrupt model: {s}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Index of another object in the same file.
pub type Ref = Option<usize>;

pub struct Nif {
    pub objects: Vec<Object>,
    pub roots: Vec<Ref>,
    /// Type of the first object that could not be read, if any; it and
    /// everything after it are missing, and references to them are `None`
    /// through [`Nif::get`].
    pub incomplete: Option<String>,
}

impl Nif {
    pub fn parse(bytes: &[u8]) -> Result<Nif> {
        let line_end = bytes
            .iter()
            .take(128)
            .position(|&b| b == b'\n')
            .ok_or(Error::NotNif)?;
        let line = String::from_utf8_lossy(&bytes[..line_end]);
        if !line.contains("File Format, Version ") {
            return Err(Error::NotNif);
        }
        let mut r = Reader::new(&bytes[line_end + 1..]);
        r.version = r.u32()?;
        if ![VERSION, OLD_VERSION, NETIMMERSE_VERSION].contains(&r.version) {
            return Err(Error::UnsupportedVersion { version: r.version });
        }
        if !r.old() {
            r.u32()?; // user version
        }
        let count = r.u32()? as usize;
        let (types, index) = if r.netimmerse() {
            (Vec::new(), Vec::new())
        } else {
            let type_count = r.u16()? as usize;
            let types = r.list(type_count, 4, Reader::string)?;
            let index = r.u16s(count)?;
            let groups = r.u32()? as usize;
            r.skip(groups * 4)?;
            (types, index)
        };

        // Bounded by the file size, as each object takes at least four bytes.
        let mut objects = Vec::with_capacity(count.min(r.remaining() / 4));
        let mut incomplete = None;
        let mut index = index.into_iter();
        for i in 0..count {
            // 4.2.2.0 has no index; its objects start with their type name.
            let name = match index.next() {
                None => r.string()?,
                Some(t) => {
                    let name = types
                        .get((t & TYPE_INDEX_MASK) as usize)
                        .ok_or_else(|| Error::Corrupt(format!("type index {t} out of range")))?;
                    if r.u32()? != 0 {
                        return Err(Error::Corrupt(format!("no separator before object {i}")));
                    }
                    name.clone()
                }
            };
            match Object::read(&name, &mut r)? {
                Some(o) => objects.push(o),
                None => {
                    incomplete = Some(name);
                    break;
                }
            }
        }
        let roots = if incomplete.is_none() {
            let roots = r.references()?;
            if r.remaining() != 0 {
                return Err(Error::Corrupt(format!("{} trailing bytes", r.remaining())));
            }
            roots
        } else if objects.is_empty() {
            Vec::new()
        } else {
            // The scene root comes first in the game's models.
            vec![Some(0)]
        };
        Ok(Nif {
            objects,
            roots,
            incomplete,
        })
    }

    pub fn get(&self, r: Ref) -> Option<&Object> {
        self.objects.get(r?)
    }

    /// The radius stored for the model: a float at bytes 8 to 11 of the
    /// `ppd` binary extra data on its first root.
    pub fn stored_radius(&self) -> Option<f32> {
        let root = self.get(*self.roots.first()?)?.scene()?;
        root.extra_data.iter().find_map(|&r| {
            let e = self.get_as::<ExtraData>(r).filter(|e| e.name == "ppd")?;
            let ExtraValue::Binary(bytes) = &e.value else {
                return None;
            };
            Some(f32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?))
        })
    }

    /// Whether a shape is shadow geometry: a rough hull the game casts
    /// shadows with and never draws, hugging the mesh it shadows.
    pub fn casts_shadow_only(&self, av: &SceneObject) -> bool {
        av.extra_data.iter().any(|&r| {
            self.get_as::<ExtraData>(r).is_some_and(|e| {
                e.name == "Sg" && matches!(e.value, ExtraValue::Integer(n) if n != 0)
            })
        })
    }

    /// Every visible triangle mesh reachable from the roots, with its transform
    /// relative to the model and the properties in effect for it: its own,
    /// then those inherited from its parents, nearest first.
    pub fn shapes(&self) -> Vec<Placed<'_>> {
        self.placed(&self.roots, true, |o, av, p| self.drawn_shape(o, av, p))
    }

    /// Every visible particle system reachable from the roots, placed as
    /// [`Nif::shapes`] places meshes.
    pub fn particle_systems(&self) -> Vec<(&ParticleSystem, Placed<'_>)> {
        self.placed(&self.roots, true, |object, _, place| match object {
            Object::ParticleSystem(system) => Some((system, place.of(&system.shape))),
            _ => None,
        })
    }

    /// Every particle object of the older format reachable from the roots
    /// below a visible node, whether or not it's hidden itself. Each is
    /// placed at its parent node, with its own properties before the
    /// inherited ones and its own index ending the path.
    pub fn old_particle_systems(&self) -> Vec<(&OldParticles, Placed<'_>)> {
        let found = self.placed(&self.roots, true, |object, _, place| {
            let Object::Node(node) = object else {
                return None;
            };
            let found: Vec<_> = node
                .children
                .iter()
                .filter_map(|&c| Some((c?, self.get_as::<OldParticles>(c)?)))
                .map(|(c, p)| {
                    let mut placed = place.of(&p.shape);
                    placed.path.push(c);
                    let own = p.shape.av.properties.iter().copied();
                    placed.properties.splice(0..0, own);
                    (p, placed)
                })
                .collect();
            Some(found)
        });
        found.into_iter().flatten().collect()
    }

    /// Every visible triangle mesh at or below the scene object `r`, placed
    /// relative to `r` as if `r` had no transform of its own.
    pub fn shapes_below(&self, r: Ref) -> Vec<Placed<'_>> {
        self.placed(&[r], false, |o, av, p| self.drawn_shape(o, av, p))
    }

    /// `object` placed at `place`, if it's a mesh that's drawn.
    fn drawn_shape<'a>(
        &self,
        object: &'a Object,
        av: &SceneObject,
        place: Place<'_>,
    ) -> Option<Placed<'a>> {
        match object {
            Object::Shape(shape) if !self.casts_shadow_only(av) => Some(place.of(shape)),
            _ => None,
        }
    }

    /// What `pick` makes of each visible scene object reachable from
    /// `roots`, placed with or without the roots' own transforms.
    fn placed<'a, T>(
        &'a self,
        roots: &[Ref],
        root_placed: bool,
        pick: impl Fn(&'a Object, &'a SceneObject, Place<'_>) -> Option<T>,
    ) -> Vec<T> {
        let mut out = Vec::new();
        // Each walk below leaves `props` and `path` empty again.
        let mut walk = Walk {
            props: Vec::new(),
            path: Vec::new(),
            budget: self.objects.len().saturating_mul(VISITS_PER_OBJECT),
        };
        for &root in roots {
            let parent = match self.get(root).and_then(Object::scene) {
                Some(av) if !root_placed => av.transform.inverse(),
                _ => Transform::IDENTITY,
            };
            self.walk(root, parent, &mut walk, &pick, &mut out);
        }
        out
    }

    fn walk<'a, T>(
        &'a self,
        r: Ref,
        parent: Transform,
        walk: &mut Walk,
        pick: &impl Fn(&'a Object, &'a SceneObject, Place<'_>) -> Option<T>,
        out: &mut Vec<T>,
    ) {
        let Some(index) =
            r.filter(|i| walk.path.len() <= MAX_SCENE_DEPTH && !walk.path.contains(i))
        else {
            return;
        };
        let Some(left) = walk.budget.checked_sub(1) else {
            return;
        };
        walk.budget = left;
        let Some(object) = self.get(r) else { return };
        let Some(av) = object.scene().filter(|av| !av.hidden()) else {
            return;
        };
        let transform = parent.then(&av.transform);
        let inherited = walk.props.len();
        walk.props.splice(0..0, av.properties.iter().copied());
        walk.path.push(index);
        let place = Place {
            transform,
            properties: &walk.props,
            path: &walk.path,
        };
        if let Some(found) = pick(object, av, place) {
            out.push(found);
        }
        if let Object::Node(node) = object {
            for &c in &node.children {
                self.walk(c, transform, walk, pick, out);
            }
        }
        walk.path.pop();
        let added = walk.props.len() - inherited;
        walk.props.drain(0..added);
    }

    /// The object `r` refers to, if it is a `T`.
    pub fn get_as<T: ObjectType>(&self, r: Ref) -> Option<&T> {
        self.get(r).and_then(T::of)
    }

    /// The first property of type `T` among `props`.
    pub fn property<T: ObjectType>(&self, props: &[Ref]) -> Option<&T> {
        props.iter().find_map(|&p| self.get_as(p))
    }
}

/// The state of a walk down the scene graph.
struct Walk {
    props: Vec<Ref>,
    path: Vec<usize>,
    budget: usize,
}

/// Where the walk has reached a scene object.
struct Place<'p> {
    transform: Transform,
    properties: &'p [Ref],
    path: &'p [usize],
}

impl Place<'_> {
    fn of<'a>(&self, shape: &'a Shape) -> Placed<'a> {
        Placed {
            shape,
            transform: self.transform,
            properties: self.properties.to_vec(),
            path: self.path.to_vec(),
        }
    }
}

/// A mesh, or a particle system's shape, placed in its model.
pub struct Placed<'a> {
    pub shape: &'a Shape,
    pub transform: Transform,
    pub properties: Vec<Ref>,
    /// The scene objects from the root down to the shape.
    pub path: Vec<usize>,
}

/// Rotation, then uniform scale, then translation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub translation: [f32; 3],
    /// Rows of the rotation matrix, as stored; it rotates column vectors.
    pub rotation: [[f32; 3]; 3],
    pub scale: f32,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        translation: [0.0; 3],
        rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        scale: 1.0,
    };

    /// Maps a point from this transform's space to its parent's.
    pub fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let r = self.rotate(p);
        std::array::from_fn(|i| r[i] * self.scale + self.translation[i])
    }

    pub fn rotate(&self, v: [f32; 3]) -> [f32; 3] {
        self.rotation
            .map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
    }

    /// The transform that undoes this one; identity for one that scales to
    /// nothing.
    pub fn inverse(&self) -> Transform {
        if self.scale == 0.0 {
            return Transform::IDENTITY;
        }
        let r = &self.rotation;
        let rotation = std::array::from_fn(|i| std::array::from_fn(|j| r[j][i]));
        let undo = Transform {
            translation: [0.0; 3],
            rotation,
            scale: 1.0 / self.scale,
        };
        let t = undo.apply(self.translation);
        Transform {
            translation: t.map(|v| -v),
            ..undo
        }
    }

    /// `child` expressed in this transform's parent space.
    pub fn then(&self, child: &Transform) -> Transform {
        let m = |i: usize, j: usize| {
            (0..3)
                .map(|k| self.rotation[i][k] * child.rotation[k][j])
                .sum()
        };
        Transform {
            translation: self.apply(child.translation),
            rotation: std::array::from_fn(|i| std::array::from_fn(|j| m(i, j))),
            scale: self.scale * child.scale,
        }
    }
}

/// Bounds-checked little-endian reader.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    version: u32,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Reader {
            buf,
            pos: 0,
            version: VERSION,
        }
    }
    /// Whether this is a 10.0.1.0 or 4.2.2.0 file.
    fn old(&self) -> bool {
        self.version < VERSION
    }
    /// Whether this is a 4.2.2.0 file.
    fn netimmerse(&self) -> bool {
        self.version == NETIMMERSE_VERSION
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        self.ensure(n)?;
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.bytes(n).map(drop)
    }
    /// Fails unless `n` more bytes remain, so a corrupt count fails at once
    /// rather than after reading that many items.
    fn ensure(&self, n: usize) -> Result<()> {
        if n > self.remaining() {
            return Err(Error::Corrupt(format!(
                "truncated at byte {} (+{n})",
                self.pos
            )));
        }
        Ok(())
    }
    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.f32()?;
        }
        Ok(out)
    }
    /// `n` items of `N` values each.
    fn array<T: Le<W>, const W: usize, const N: usize>(&mut self, n: usize) -> Result<Vec<[T; N]>> {
        // Check the length up front so a corrupt count cannot allocate much.
        let bytes = self.bytes(n.saturating_mul(N * W))?;
        Ok(bytes
            .as_chunks::<W>()
            .0
            .as_chunks::<N>()
            .0
            .iter()
            .map(|c| c.map(T::from_le))
            .collect())
    }
    fn float_array<const N: usize>(&mut self, n: usize) -> Result<Vec<[f32; N]>> {
        self.array(n)
    }
    fn u16_array<const N: usize>(&mut self, n: usize) -> Result<Vec<[u16; N]>> {
        self.array(n)
    }
    fn f32s(&mut self, n: usize) -> Result<Vec<f32>> {
        Ok(self.float_array::<1>(n)?.into_iter().map(|[v]| v).collect())
    }
    fn u16s(&mut self, n: usize) -> Result<Vec<u16>> {
        Ok(self.u16_array::<1>(n)?.into_iter().map(|[v]| v).collect())
    }
    /// `n` items read by `item`, each taking at least `min_size` bytes, so a
    /// corrupt count fails before reading any.
    fn list<T>(
        &mut self,
        n: usize,
        min_size: usize,
        mut item: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        self.ensure(n.saturating_mul(min_size))?;
        (0..n).map(|_| item(self)).collect()
    }
    /// An array that's there only if a flag before it is set; empty if not.
    fn flagged<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<Vec<T>>) -> Result<Vec<T>> {
        if self.bool()? {
            read(self)
        } else {
            Ok(Vec::new())
        }
    }
    fn reference(&mut self) -> Result<Ref> {
        let v = self.u32()? as i32;
        Ok(usize::try_from(v).ok())
    }
    fn references(&mut self) -> Result<Vec<Ref>> {
        let n = self.u32()? as usize;
        self.list(n, 4, Reader::reference)
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u32()? as usize;
        Ok(self.bytes(n)?.iter().map(|&b| b as char).collect())
    }
}

/// A value stored as `W` little-endian bytes.
trait Le<const W: usize>: Sized {
    fn from_le(bytes: [u8; W]) -> Self;
}

impl Le<4> for f32 {
    fn from_le(bytes: [u8; 4]) -> Self {
        f32::from_le_bytes(bytes)
    }
}

impl Le<2> for u16 {
    fn from_le(bytes: [u8; 2]) -> Self {
        u16::from_le_bytes(bytes)
    }
}

#[cfg(test)]
mod tests;
