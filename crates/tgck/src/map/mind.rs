//! Minds: what an organization or a unit has been ordered to do and how far
//! it's got, laid out as `organization_mind`, `element_mind`, `mind_base`
//! and `command` in [`rmp.ksy`]. A plane's is in [`super::flight`].
//!
//! [`rmp.ksy`]: https://github.com/rowanseymour/aak2/blob/main/docs/formats/rmp.ksy

use super::actor::Updatable;
use super::flight::AircraftMind;
use crate::{Cursor, Result, Writer};

/// The Mind component of an organization, a unit or a plane.
#[derive(Debug, Clone, PartialEq)]
pub enum Mind {
    Organization(OrganizationMind),
    Element(ElementMind),
    Aircraft(AircraftMind),
}

/// A state's activity while it's the one the mind is in.
pub const ACTIVE: u32 = 2;

/// A facing that's none.
pub const NO_FACING: [f32; 2] = [0.0, -1.0];

/// The `mind_base` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct MindBase {
    pub updatable: Updatable,
    pub version: u32,
    pub denizen_jobs: u32,
    pub target: u32,
    /// Orders queued after the current one, first to be taken first.
    pub commands: Vec<Command>,
    pub attack_target: Option<u32>,
    /// The names of the states it's in.
    pub states: Option<Vec<String>>,
    /// The order it's carrying out; the outer `None` where the version
    /// lacks it, the inner where it has none.
    pub command: Option<Option<Command>>,
}

/// A `command` of `rmp.ksy`: an order for an actor.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub version: u32,
    pub name: String,
    pub flags: u32,
    pub target: u32,
    pub template: String,
    pub position: [f32; 2],
    pub facing: [f32; 2],
    pub speed: f32,
    pub queued: u8,
    pub option: Option<u8>,
    pub formation: Option<String>,
    /// The layout's record as bytes, where flag 0x20 is set.
    pub layout: Option<Vec<u8>>,
    pub property: Option<String>,
}

impl Command {
    pub const TARGET: u32 = 0x1;
    pub const POSITION: u32 = 0x4;
    pub const FACING: u32 = 0x8;
    pub const SPEED: u32 = 0x10;
    pub const LAYOUT: u32 = 0x20;
    pub const FORMATION: u32 = 0x80;
    pub const OPTION: u32 = 0x200;
    const MAX_VERSION: u32 = 3;

    /// An order `name` with nothing set, in the newest version.
    pub fn new(name: &str) -> Command {
        Command {
            version: Self::MAX_VERSION,
            name: name.to_string(),
            flags: 0,
            target: 0,
            template: String::new(),
            position: [0.0; 2],
            facing: [0.0; 2],
            speed: 0.0,
            queued: 0,
            option: Some(0),
            formation: Some(String::new()),
            layout: None,
            property: Some(String::new()),
        }
    }

    /// Its target's thing id, where it counts.
    pub fn target(&self) -> Option<u32> {
        (self.flags & Self::TARGET != 0 && self.target != 0).then_some(self.target)
    }

    /// Its position, where it counts.
    pub fn position(&self) -> Option<[f32; 2]> {
        (self.flags & Self::POSITION != 0).then_some(self.position)
    }

    /// Its facing, where it counts.
    pub fn facing(&self) -> Option<[f32; 2]> {
        (self.flags & Self::FACING != 0).then_some(self.facing)
    }

    /// Its formation's id, where it counts.
    pub fn formation(&self) -> Option<&str> {
        let set = self.flags & Self::FORMATION != 0;
        self.formation.as_deref().filter(|f| set && !f.is_empty())
    }

    pub(super) fn parse(cur: &mut Cursor) -> Result<Self> {
        let v = cur.version("command", 0..=Self::MAX_VERSION)?;
        let name = cur.string()?;
        let flags = cur.u32()?;
        Ok(Command {
            version: v,
            name,
            flags,
            target: cur.u32()?,
            template: cur.string()?,
            position: cur.f32s()?,
            facing: cur.f32s()?,
            speed: cur.f32()?,
            queued: cur.u8()?,
            option: cur.optional(v >= 3, Cursor::u8)?,
            formation: cur.optional(v >= 1, Cursor::string)?,
            layout: cur.optional(flags & Self::LAYOUT != 0, |cur| {
                let start = cur.pos();
                cur.string()?;
                cur.expect("layout version", 0)?;
                cur.string()?;
                cur.strings()?;
                Ok(cur.since(start).to_vec())
            })?,
            property: cur.optional(v >= 2, Cursor::string)?,
        })
    }

    pub(super) fn write(&self, w: &mut Writer) -> Result<()> {
        let v = self.version;
        w.u32(v);
        w.string(&self.name)?;
        w.u32(self.flags);
        w.u32(self.target);
        w.string(&self.template)?;
        w.f32s(&self.position);
        w.f32s(&self.facing);
        w.f32(self.speed);
        w.u8(self.queued);
        w.optional(v >= 3, "command's option", self.option, Writer::u8)?;
        let formation = self.formation.as_deref();
        w.optional(v >= 1, "command's formation", formation, Writer::string)?;
        let layout = self.layout.as_deref();
        let has_layout = self.flags & Self::LAYOUT != 0;
        w.optional(has_layout, "command's layout", layout, Writer::bytes)?;
        let property = self.property.as_deref();
        w.optional(v >= 2, "command's property", property, Writer::string)
    }
}

/// A mind's state with no orders, in the newest version, `updatable`
/// unscheduled.
impl Default for MindBase {
    fn default() -> MindBase {
        MindBase {
            updatable: Updatable { version: 1, id: -1 },
            version: Self::MAX_VERSION,
            denizen_jobs: 0,
            target: 0,
            commands: Vec::new(),
            attack_target: Some(0),
            states: Some(Vec::new()),
            command: Some(None),
        }
    }
}

impl MindBase {
    const MAX_VERSION: u32 = 3;

    pub(super) fn parse(cur: &mut Cursor) -> Result<Self> {
        let updatable = Updatable::parse(cur)?;
        let v = cur.version("mind", 0..=Self::MAX_VERSION)?;
        Ok(MindBase {
            updatable,
            version: v,
            denizen_jobs: cur.u32()?,
            target: cur.u32()?,
            commands: cur.list(Command::parse)?,
            attack_target: cur.optional(v >= 1, Cursor::u32)?,
            states: cur.optional(v >= 1, Cursor::strings)?,
            command: cur.optional(v >= 3, |cur| {
                let has = cur.bool("mind's command flag")?;
                cur.optional(has, Command::parse)
            })?,
        })
    }

    pub(super) fn write(&self, w: &mut Writer) -> Result<()> {
        let v = self.version;
        self.updatable.write(w);
        w.u32(v);
        w.u32(self.denizen_jobs);
        w.u32(self.target);
        w.list("commands", &self.commands, |w, c| c.write(w))?;
        w.optional(
            v >= 1,
            "mind's attack target",
            self.attack_target,
            Writer::u32,
        )?;
        let states = self.states.as_deref();
        w.optional(v >= 1, "mind's states", states, |w, s| {
            w.strings("states", s)
        })?;
        w.optional(v >= 3, "mind's command", self.command.as_ref(), |w, c| {
            w.bool(c.is_some());
            c.as_ref().map_or(Ok(()), |c| c.write(w))
        })
    }
}

/// A value of a mind's record, read and written alike.
trait Field: Sized {
    fn read(cur: &mut Cursor) -> Result<Self>;
    fn put(&self, w: &mut Writer) -> Result<()>;
}

macro_rules! plain_fields {
    ($($ty:ty: $read:expr, $put:expr;)*) => {$(
        impl Field for $ty {
            fn read(cur: &mut Cursor) -> Result<Self> {
                $read(cur)
            }
            fn put(&self, w: &mut Writer) -> Result<()> {
                $put(w, self);
                Ok(())
            }
        }
    )*};
}

plain_fields! {
    u8: Cursor::u8, |w: &mut Writer, v: &u8| w.u8(*v);
    u32: Cursor::u32, |w: &mut Writer, v: &u32| w.u32(*v);
    i32: Cursor::i32, |w: &mut Writer, v: &i32| w.i32(*v);
    f32: Cursor::f32, |w: &mut Writer, v: &f32| w.f32(*v);
    [f32; 2]: Cursor::f32s, |w: &mut Writer, v: &[f32; 2]| w.f32s(v);
}

impl Field for String {
    fn read(cur: &mut Cursor) -> Result<Self> {
        cur.string()
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.string(self)
    }
}

impl Field for Vec<u32> {
    fn read(cur: &mut Cursor) -> Result<Self> {
        cur.u32s()
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.u32s("ids", self)
    }
}

impl Field for Vec<[u32; 2]> {
    fn read(cur: &mut Cursor) -> Result<Self> {
        cur.list(|cur| Ok([cur.u32()?, cur.u32()?]))
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.list("pairs", self, |w, p| {
            p.iter().for_each(|&v| w.u32(v));
            Ok(())
        })
    }
}

impl<const N: usize> Field for [u8; N] {
    fn read(cur: &mut Cursor) -> Result<Self> {
        Ok(cur.bytes(N)?.try_into().expect("N bytes"))
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.bytes(self);
        Ok(())
    }
}

/// A `path` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct MovePath {
    /// Its points, its end first and the next last.
    pub points: Vec<PathPoint>,
    /// The index of the point it's heading for; -1 for none.
    pub current: i32,
}

impl Default for MovePath {
    fn default() -> Self {
        MovePath {
            points: Vec::new(),
            current: -1,
        }
    }
}

impl Field for MovePath {
    fn read(cur: &mut Cursor) -> Result<Self> {
        cur.expect("path version", 0)?;
        Ok(MovePath {
            points: cur.list(PathPoint::read)?,
            current: cur.i32()?,
        })
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.u32(0);
        w.list("path points", &self.points, |w, p| p.put(w))?;
        w.i32(self.current);
        Ok(())
    }
}

/// A `path_point` of `rmp.ksy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPoint {
    pub at: [f32; 2],
    /// The way along the leg that ends here, a unit vector.
    pub heading: [f32; 2],
    /// [`PathPoint::PLANNED`], or another kind.
    pub kind: u32,
    /// How many times the unit has failed to reach it.
    pub failures: u32,
    pub unused: u32,
    /// On a copy of a leader's route, the leader's point this one was
    /// made from; on a route of its own, the point itself.
    pub source: [f32; 2],
}

impl PathPoint {
    /// The kind of a point of a planned route.
    pub const PLANNED: u32 = 1;

    /// A point of a planned route at `at`, made from `source`, ending a
    /// leg along `heading`.
    pub fn new(at: [f32; 2], heading: [f32; 2], source: [f32; 2]) -> PathPoint {
        PathPoint {
            at,
            heading,
            kind: PathPoint::PLANNED,
            failures: 0,
            unused: 0,
            source,
        }
    }
}

impl Field for PathPoint {
    fn read(cur: &mut Cursor) -> Result<Self> {
        Ok(PathPoint {
            at: cur.f32s()?,
            heading: cur.f32s()?,
            kind: cur.u32()?,
            failures: cur.u32()?,
            unused: cur.u32()?,
            source: cur.f32s()?,
        })
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.f32s(&self.at);
        w.f32s(&self.heading);
        w.u32(self.kind);
        w.u32(self.failures);
        w.u32(self.unused);
        w.f32s(&self.source);
        Ok(())
    }
}

/// A unit's `move_blocked`: the last thing that blocked its move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blocked {
    pub kind: u32,
    pub blocker: u32,
    pub tile: [i32; 2],
    pub direction: [f32; 2],
}

impl Default for Blocked {
    fn default() -> Self {
        Blocked {
            kind: 0,
            blocker: 0,
            tile: [0, 0],
            direction: NO_FACING,
        }
    }
}

impl Field for Blocked {
    fn read(cur: &mut Cursor) -> Result<Self> {
        Ok(Blocked {
            kind: cur.u32()?,
            blocker: cur.u32()?,
            tile: [cur.i32()?, cur.i32()?],
            direction: cur.f32s()?,
        })
    }
    fn put(&self, w: &mut Writer) -> Result<()> {
        w.u32(self.kind);
        w.u32(self.blocker);
        self.tile.iter().for_each(|&t| w.i32(t));
        w.f32s(&self.direction);
        Ok(())
    }
}

/// Declares a record of [`Field`]s read in order, each either always there
/// or there when its condition on the record's version `$v` (and the
/// fields before it) holds, in which case it's an `Option`.
macro_rules! record {
    (
        $(#[$meta:meta])*
        $name:ident($v:ident) {
            $($(#[$fmeta:meta])* $field:ident: $ty:ty $(where $cond:expr)?,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $($(#[$fmeta])* pub $field: record!(@type $ty $(, $cond)?),)*
        }

        impl $name {
            fn parse(cur: &mut Cursor, $v: u32) -> Result<Self> {
                $(let $field = record!(@read cur, $ty $(, $cond)?);)*
                Ok($name { $($field,)* })
            }

            /// One of version `$v` with every field it has at its type's
            /// default.
            pub fn empty($v: u32) -> Self {
                $name { $($field: record!(@empty $ty $(, $cond)?),)* }
            }

            fn write(&self, w: &mut Writer, $v: u32) -> Result<()> {
                let $name { $($field,)* } = self;
                $(record!(@write w, $field, $ty $(, $cond)?);)*
                Ok(())
            }
        }
    };
    (@type $ty:ty) => { $ty };
    (@type $ty:ty, $cond:expr) => { Option<$ty> };
    (@empty $ty:ty) => { <$ty>::default() };
    (@empty $ty:ty, $cond:expr) => { ($cond).then(<$ty>::default) };
    (@read $cur:ident, $ty:ty) => { <$ty as Field>::read($cur)? };
    (@read $cur:ident, $ty:ty, $cond:expr) => {
        $cur.optional($cond, <$ty as Field>::read)?
    };
    (@write $w:ident, $field:ident, $ty:ty) => { Field::put($field, $w)? };
    (@write $w:ident, $field:ident, $ty:ty, $cond:expr) => {
        $w.optional($cond, stringify!($field), $field.as_ref(), |w, f| Field::put(f, w))?
    };
}

record! {
    /// An `element_mind_rest` of `rmp.ksy`: a unit's states. Each
    /// `*_activity` is [`ACTIVE`] for the state it's in.
    ElementMindRest(v) {
        aggressiveness: u32,
        sleep_activity: u32,
        sleep_next_pack_check: f32 where v >= 9,
        move_activity: u32,
        move_target: u32,
        move_destination: [f32; 2],
        move_facing: [f32; 2],
        move_speed: f32,
        move_plans: u32,
        move_state: u32,
        move_precision: u32,
        move_planned_destination: [f32; 2],
        move_turn_lead: f32,
        move_last_sidestep: f32 where v >= 12,
        move_path: MovePath,
        move_blocked: Blocked where v >= 10,
        old: u8 where (5..7).contains(&v),
        move_kept_up: f32 where v >= 7,
        kill_activity: u32,
        kill_target: u32,
        old2: [u8; 29] where v < 4,
        engage_activity: u32,
        engage_target: u32,
        engage_old: u32,
        engage_unused: u32,
        engage_retarget: u8,
        repair_activity: u32,
        repair_approaching: u8,
        repair_target: u32,
        repair_raze: u8 where v >= 8,
        join_activity: u32,
        join_target: u32,
        reattach_activity: u32,
        engage_after: f32 where v >= 3,
        bombard_activity: u32 where v >= 4,
        old3: u8 where (4..6).contains(&v),
        bombard_target: u32 where v >= 4,
        bombard_location: [f32; 2] where v >= 4,
        bombard_target_name: String where v >= 4,
        unpack_activity: u32 where v >= 9,
        unpack_location: [f32; 2] where v >= 9,
        unpack_facing: [f32; 2] where v >= 13,
        unload_next: f32 where v >= 11,
        deploy_location: [f32; 2] where v >= 11,
        deploy_blocked: u32 where v >= 11,
        deploy_target: u32 where v >= 11,
        unload_activity: u32 where v >= 14,
        deploy_activity: u32 where v >= 14,
    }
}

record! {
    /// An `organization_mind_rest` of `rmp.ksy`: an organization's states.
    /// Each `*_activity` is [`ACTIVE`] for the state it's in.
    OrganizationMindRest(v) {
        actors: Vec<u32>,
        sleep_activity: u32,
        sleep_placing: u8 where v >= 9,
        sleep_placings: u32 where v >= 9,
        sleep_on_leader: u8 where v >= 12,
        rampage_activity: u32,
        rampage_gathering: u8,
        move_activity: u32,
        move_target: u32,
        move_destination: [f32; 2],
        move_facing: [f32; 2],
        move_speed: f32,
        move_plans: u32,
        move_requested_destination: [f32; 2] where v >= 15,
        move_path: MovePath,
        move_formation: i32 where v >= 3,
        kill_activity: u32,
        kill_target: u32,
        bombard_activity: u32,
        old: u8 where v < 8,
        bombard_target: u32,
        bombard_target_name: String where v >= 6,
        bombard_location: [f32; 2] where v >= 6,
        siege_activity: u32 where v >= 4,
        siege_target: u32 where v >= 4,
        siege_city: u32 where v == 4 || v >= 13,
        chasing_activity: u32,
        chasing_target: u32,
        construct_activity: u32,
        construct_approaching: u8,
        construct_template: String,
        construct_location: [f32; 2],
        construct_value: i32 where v >= 11,
        construct_facing: [f32; 2] where v >= 20,
        repair_activity: u32,
        repair_approaching: u8,
        repair_target: u32,
        repair_raze: u8 where v >= 10,
        guard_activity: u32,
        guard_doing: u32,
        guard_sent_back: u8,
        guard_target: u32,
        guard_location: [f32; 2],
        guard_facing: [f32; 2],
        regroup_activity: u32,
        reform_activity: u32,
        reform_started: f32,
        engage_activity: u32,
        engage_targets: Vec<[u32; 2]>,
        engage_siege_city: u32 where v >= 18,
        engage_all_fighting: u8 where v >= 19,
        engage_old: u8 where v >= 5,
        retreat_activity: u32,
        retreat_location: [f32; 2],
        retreat_started: f32,
        rout_activity: u32,
        rout_old: [u8; 8],
        rout_started: f32,
        explore_activity: u32,
        explore_around: [f32; 2],
        explore_heading: [f32; 2],
        explore_heading_score: f32 where v >= 17,
        explore_heading_known: u32 where v >= 17,
        explore_kind: u32 where v >= 17,
        join_activity: u32,
        join_target: u32,
        join_arrived: u8,
        join_portal: u8 where v >= 7,
        join_through: Vec<u32> where v >= 7,
        exhausted_activity: u32,
        unpack_activity: u32 where v >= 14,
        unpack_location: [f32; 2] where v >= 14,
        unpack_facing: [f32; 2] where v >= 21,
        unpack_tries: u32 where v >= 16,
        pack_activity: u32 where v >= 14,
    }
}

/// An `element_mind` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementMind {
    pub version: u32,
    pub base: Option<MindBase>,
    pub rest: Option<ElementMindRest>,
}

/// An `organization_mind` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct OrganizationMind {
    pub version: u32,
    pub base: Option<MindBase>,
    pub facing: Option<[f32; 2]>,
    pub rest: Option<OrganizationMindRest>,
}

impl ElementMind {
    const MAX_VERSION: u32 = 14;

    fn parse(cur: &mut Cursor) -> Result<Self> {
        let v = cur.version("element mind", 0..=Self::MAX_VERSION)?;
        Ok(ElementMind {
            version: v,
            base: cur.optional(v >= 1, MindBase::parse)?,
            rest: cur.optional(v >= 2, |cur| ElementMindRest::parse(cur, v))?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        let v = self.version;
        w.u32(v);
        w.optional(v >= 1, "mind base", self.base.as_ref(), |w, b| b.write(w))?;
        w.optional(v >= 2, "unit mind", self.rest.as_ref(), |w, r| {
            r.write(w, v)
        })
    }
}

/// The mind of a unit with no orders, resting, in the newest version.
impl Default for ElementMind {
    fn default() -> ElementMind {
        let v = Self::MAX_VERSION;
        let mut rest = ElementMindRest::empty(v);
        rest.aggressiveness = 1;
        rest.sleep_activity = ACTIVE;
        rest.move_facing = NO_FACING;
        rest.move_blocked = Some(Blocked::default());
        rest.engage_unused = 3;
        rest.unpack_facing = Some(NO_FACING);
        let base = MindBase {
            states: Some(vec!["uai_sleep".into()]),
            ..MindBase::default()
        };
        ElementMind {
            version: v,
            base: Some(base),
            rest: Some(rest),
        }
    }
}

/// The mind of an organization with no orders, in the newest version.
impl Default for OrganizationMind {
    fn default() -> OrganizationMind {
        let v = Self::MAX_VERSION;
        let mut rest = OrganizationMindRest::empty(v);
        rest.move_facing = NO_FACING;
        rest.construct_value = Some(-1);
        rest.construct_facing = Some(NO_FACING);
        rest.guard_facing = NO_FACING;
        rest.explore_around = NO_FACING;
        rest.explore_heading = NO_FACING;
        rest.explore_heading_score = Some(-10000.0);
        rest.explore_kind = Some(1);
        rest.unpack_facing = Some(NO_FACING);
        OrganizationMind {
            version: v,
            base: Some(MindBase::default()),
            facing: Some([0.0, 0.0]),
            rest: Some(rest),
        }
    }
}

impl OrganizationMind {
    const MAX_VERSION: u32 = 21;

    fn parse(cur: &mut Cursor) -> Result<Self> {
        let v = cur.version("organization mind", 0..=Self::MAX_VERSION)?;
        Ok(OrganizationMind {
            version: v,
            base: cur.optional(v >= 1, MindBase::parse)?,
            facing: cur.optional(v >= 1, Cursor::f32s)?,
            rest: cur.optional(v >= 2, |cur| OrganizationMindRest::parse(cur, v))?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        let v = self.version;
        w.u32(v);
        w.optional(v >= 1, "mind base", self.base.as_ref(), |w, b| b.write(w))?;
        w.optional(v >= 1, "mind's facing", self.facing, |w, f| w.f32s(&f))?;
        let rest = self.rest.as_ref();
        w.optional(v >= 2, "organization mind", rest, |w, r| r.write(w, v))
    }
}

impl Mind {
    /// Reads the mind of an organization (`organization` true) or a unit.
    pub(super) fn parse(cur: &mut Cursor, organization: bool) -> Result<Self> {
        Ok(match organization {
            true => Mind::Organization(OrganizationMind::parse(cur)?),
            false => Mind::Element(ElementMind::parse(cur)?),
        })
    }

    pub(super) fn write(&self, w: &mut Writer) -> Result<()> {
        match self {
            Mind::Organization(m) => m.write(w),
            Mind::Element(m) => m.write(w),
            Mind::Aircraft(m) => m.write(w),
        }
    }

    pub fn base(&self) -> Option<&MindBase> {
        match self {
            Mind::Organization(m) => m.base.as_ref(),
            Mind::Element(m) => m.base.as_ref(),
            Mind::Aircraft(m) => Some(&m.base),
        }
    }

    pub fn base_mut(&mut self) -> Option<&mut MindBase> {
        match self {
            Mind::Organization(m) => m.base.as_mut(),
            Mind::Element(m) => m.base.as_mut(),
            Mind::Aircraft(m) => Some(&mut m.base),
        }
    }

    pub(super) fn updatable(&self) -> Option<Updatable> {
        self.base().map(|b| b.updatable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(mind: &Mind, organization: bool) {
        let mut w = Writer::default();
        mind.write(&mut w).unwrap();
        let bytes = w.0;
        let mut cur = Cursor::new(&bytes);
        assert_eq!(&Mind::parse(&mut cur, organization).unwrap(), mind);
        assert!(cur.at_end());
    }

    fn queued() -> Vec<Command> {
        let mut layout = Command::new("commission");
        layout.flags = Command::LAYOUT;
        let mut w = Writer::default();
        w.string("layout_id").unwrap();
        w.u32(0);
        w.string("layout_id").unwrap();
        w.strings("slots", &["a".into(), String::new()]).unwrap();
        layout.layout = Some(w.0);
        let mut old = Command::new("move");
        (old.version, old.option, old.formation, old.property) = (0, None, None, None);
        vec![layout, old]
    }

    #[test]
    fn minds_of_every_version_write_back_as_read() {
        for v in 0..=OrganizationMind::MAX_VERSION {
            let base = MindBase {
                commands: queued(),
                ..Default::default()
            };
            let mind = OrganizationMind {
                version: v,
                base: (v >= 1).then_some(base),
                facing: (v >= 1).then_some([0.0, 1.0]),
                rest: (v >= 2).then(|| OrganizationMindRest::empty(v)),
            };
            round_trip(&Mind::Organization(mind), true);
        }
        for v in 0..=ElementMind::MAX_VERSION {
            let mind = ElementMind {
                version: v,
                base: (v >= 1).then(MindBase::default),
                rest: (v >= 2).then(|| ElementMindRest::empty(v)),
            };
            round_trip(&Mind::Element(mind), false);
        }
    }

    #[test]
    fn a_new_mind_rests_and_writes_back_as_read() {
        let unit = ElementMind::default();
        let base = unit.base.as_ref().unwrap();
        assert_eq!(base.states, Some(vec!["uai_sleep".to_string()]));
        assert_eq!(unit.rest.as_ref().unwrap().sleep_activity, ACTIVE);
        round_trip(&Mind::Element(unit), false);
        round_trip(&Mind::Organization(OrganizationMind::default()), true);
    }

    #[test]
    fn a_mind_missing_a_field_its_version_has_is_not_written() {
        let mut mind = OrganizationMind::default();
        mind.rest.as_mut().unwrap().unpack_tries = None;
        let mut w = Writer::default();
        assert!(Mind::Organization(mind).write(&mut w).is_err());
    }
}
