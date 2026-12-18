//! The Organization and Element components, laid out as `organization` and
//! `element` in [`rmp.ksy`].
//!
//! [`rmp.ksy`]: ../../../../docs/formats/rmp.ksy

use super::actor::Updatable;
use super::{ReadAs, Thing};
use crate::{Cursor, Error, Field, Result, Writer};

/// The Organization component, the `organization` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Organization {
    pub updatable: Updatable,
    pub version: u32,
    pub layout: String,
    pub slots: Vec<String>,
    /// The `member` of each filled position, in position order.
    pub members: Vec<Thing>,
    pub positions: Vec<Position>,
    pub leader: i32,
    pub morale: f32,
    pub formation: i32,
    pub desired_formation: Option<i32>,
    /// `old_value`.
    pub old: Option<u32>,
    pub fighting: Option<Fighting>,
    pub level: Option<f32>,
    pub time: Option<f32>,
    pub position: Option<[f32; 2]>,
    pub hq: Option<u32>,
    pub transport: Option<u32>,
}

/// An `organization_position`, less its member, with its entry in each of
/// the per-position lists that follow it: `old`, `position_templates`,
/// `slot_positions` and `replenished`.
#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    pub index: i32,
    pub old: Option<u32>,
    pub template: Option<String>,
    pub offset: [f32; 2],
    pub replenished: Option<f32>,
}

/// The organization's fields from `efficiency` to `damage`.
#[derive(Debug, Clone, PartialEq)]
pub struct Fighting {
    pub efficiency: f32,
    pub formation_aggressive: u8,
    pub aggressive: u8,
    pub damage: Damage,
}

/// A `damage` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Damage {
    pub attacker: u32,
    pub credited: u32,
    pub name: String,
    pub amount: f32,
    pub time: f32,
    pub tail: DamageTail,
}

/// The fields of a [`Damage`] after `time`, which the world version decides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DamageTail {
    /// No more fields.
    None,
    /// `old`.
    Byte(u8),
    /// `use_kind`.
    Word(u32),
    /// `use_kind`, then `cause`.
    Words([u32; 2]),
}

/// The Element component, the `element` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementState {
    pub version: u32,
    pub updatable: Option<Updatable>,
    pub old: Option<u8>,
    pub damages: Option<Vec<Damage>>,
}

impl Organization {
    const MAX_VERSION: u32 = 10;
    /// Members are actors that may be organizations themselves; real maps go
    /// one level down, and each level costs far more stack than input.
    const MAX_DEPTH: u32 = 8;

    #[cfg(test)]
    pub(super) fn parse(cur: &mut Cursor) -> Result<Self> {
        Organization::parse_nested(cur, 0)
    }

    /// Reads an organization `depth` organizations down.
    pub(super) fn parse_nested(cur: &mut Cursor, depth: u32) -> Result<Self> {
        if depth >= Self::MAX_DEPTH {
            return Err(Error::Corrupt(format!(
                "organizations nested more than {} deep",
                Self::MAX_DEPTH
            )));
        }
        let updatable = Updatable::parse(cur)?;
        let v = cur.version("organization", 0..=Self::MAX_VERSION)?;
        cur.expect("organization layout version", 0)?;
        let layout = cur.string()?;
        let slots = cur.strings()?;
        let n = cur.u32()?;
        let mut positions = Vec::new();
        let mut members = Vec::new();
        for _ in 0..n {
            let index = cur.i32()?;
            if index >= 0 {
                members.push(Thing::parse_member(cur, depth + 1)?);
            }
            positions.push(Position {
                index,
                old: None,
                template: None,
                offset: [0.0; 2],
                replenished: None,
            });
        }
        if (2..=6).contains(&v) {
            for p in &mut positions {
                p.old = Some(cur.u32()?);
            }
        }
        if v >= 7 {
            for p in &mut positions {
                p.template = Some(cur.string()?);
            }
        }
        let leader = cur.i32()?;
        let morale = cur.f32()?;
        let formation = cur.i32()?;
        let desired_formation = cur.optional(v >= 3, Cursor::i32)?;
        let old = cur.optional(v == 0, Cursor::u32)?;
        for p in &mut positions {
            p.offset = cur.f32s()?;
        }
        if v >= 1 {
            for p in &mut positions {
                p.replenished = Some(cur.f32()?);
            }
        }
        let fighting = cur.optional(v >= 4, |cur| {
            Ok(Fighting {
                efficiency: cur.f32()?,
                formation_aggressive: cur.u8()?,
                aggressive: cur.u8()?,
                damage: Damage::parse(cur)?,
            })
        })?;
        let level = cur.optional(v >= 5, Cursor::f32)?;
        let time = cur.optional(v >= 6, Cursor::f32)?;
        let position = cur.optional(v >= 8, Cursor::f32s)?;
        let hq = cur.optional(v >= 9, Cursor::u32)?;
        let transport = cur.optional(v >= 10, Cursor::u32)?;
        Ok(Organization {
            updatable,
            version: v,
            layout,
            slots,
            members,
            positions,
            leader,
            morale,
            formation,
            desired_formation,
            old,
            fighting,
            level,
            time,
            position,
            hq,
            transport,
        })
    }

    pub(super) fn write(&self, w: &mut Writer) -> Result<()> {
        let v = self.version;
        let filled = self.positions.iter().filter(|p| p.index >= 0).count();
        if filled != self.members.len() {
            return Err(Error::Unwritable(format!(
                "{} members for {filled} filled positions",
                self.members.len()
            )));
        }
        self.updatable.write(w)?;
        w.u32(v);
        w.u32(0);
        w.string(&self.layout)?;
        w.strings("slots", &self.slots)?;
        w.count("positions", self.positions.len())?;
        let mut members = self.members.iter();
        for p in &self.positions {
            w.i32(p.index);
            if p.index >= 0 {
                members.next().unwrap().write(w, ReadAs::Member)?;
            }
        }
        for p in &self.positions {
            w.optional(
                (2..=6).contains(&v),
                "position's old value",
                p.old,
                Writer::u32,
            )?;
        }
        for p in &self.positions {
            w.optional(
                v >= 7,
                "position's template",
                p.template.as_deref(),
                Writer::string,
            )?;
        }
        w.i32(self.leader);
        w.f32(self.morale);
        w.i32(self.formation);
        w.optional(
            v >= 3,
            "desired formation",
            self.desired_formation,
            Writer::i32,
        )?;
        w.optional(v == 0, "organization's old value", self.old, Writer::u32)?;
        for p in &self.positions {
            w.f32s(&p.offset);
        }
        for p in &self.positions {
            w.optional(
                v >= 1,
                "position's replenishment",
                p.replenished,
                Writer::f32,
            )?;
        }
        w.optional(v >= 4, "fighting", self.fighting.as_ref(), |w, f| {
            w.f32(f.efficiency);
            w.u8(f.formation_aggressive);
            w.u8(f.aggressive);
            f.damage.write(w)
        })?;
        for (from, what, value) in [(5, "level", self.level), (6, "time", self.time)] {
            w.optional(v >= from, what, value, Writer::f32)?;
        }
        w.optional(v >= 8, "position", self.position, |w, p| w.f32s(&p))?;
        for (from, what, value) in [(9, "hq", self.hq), (10, "transport", self.transport)] {
            w.optional(v >= from, what, value, Writer::u32)?;
        }
        Ok(())
    }
}

impl Damage {
    /// The world versions from which the tail is a [`DamageTail::Byte`], a
    /// [`DamageTail::Word`] and [`DamageTail::Words`].
    const BYTE_WORLD_VERSION: u32 = 15;
    const WORD_WORLD_VERSION: u32 = 18;
    const WORDS_WORLD_VERSION: u32 = 20;

    fn parse(cur: &mut Cursor) -> Result<Self> {
        let world_version = cur.world_version();
        Ok(Damage {
            attacker: cur.u32()?,
            credited: cur.u32()?,
            name: cur.string()?,
            amount: cur.f32()?,
            time: cur.f32()?,
            tail: match world_version {
                ..Self::BYTE_WORLD_VERSION => DamageTail::None,
                Self::BYTE_WORLD_VERSION..Self::WORD_WORLD_VERSION => DamageTail::Byte(cur.u8()?),
                Self::WORD_WORLD_VERSION..Self::WORDS_WORLD_VERSION => DamageTail::Word(cur.u32()?),
                _ => DamageTail::Words([cur.u32()?, cur.u32()?]),
            },
        })
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        w.u32(self.attacker);
        w.u32(self.credited);
        w.string(&self.name)?;
        w.f32(self.amount);
        w.f32(self.time);
        match (self.tail, w.world_version()) {
            (DamageTail::None, ..Self::BYTE_WORLD_VERSION) => {}
            (DamageTail::Byte(b), Self::BYTE_WORLD_VERSION..Self::WORD_WORLD_VERSION) => w.u8(b),
            (DamageTail::Word(v), Self::WORD_WORLD_VERSION..Self::WORDS_WORLD_VERSION) => w.u32(v),
            (DamageTail::Words(vs), Self::WORDS_WORLD_VERSION..) => {
                vs.iter().for_each(|&v| w.u32(v));
            }
            (tail, world_version) => {
                return Err(Error::Unwritable(format!(
                    "damage tail {tail:?} in world version {world_version}"
                )));
            }
        }
        Ok(())
    }
}

impl ElementState {
    pub(super) fn parse(cur: &mut Cursor) -> Result<Self> {
        let v = cur.version("element", 0..=3)?;
        Ok(ElementState {
            version: v,
            updatable: cur.optional(v >= 1, Updatable::parse)?,
            old: cur.optional(v <= 1, Cursor::u8)?,
            damages: cur.optional(v >= 3, |cur| cur.list(Damage::parse))?,
        })
    }

    pub(super) fn write(&self, w: &mut Writer) -> Result<()> {
        let v = self.version;
        w.u32(v);
        w.optional(v >= 1, "element's updatable", self.updatable, |w, u| {
            u.write(w)
        })?;
        w.optional(v <= 1, "element's old value", self.old, Writer::u8)?;
        w.optional(
            v >= 3,
            "element's damages",
            self.damages.as_deref(),
            |w, ds| w.list("damages", ds, |w, d| d.write(w)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn damage(tail: DamageTail) -> Damage {
        Damage {
            attacker: 1,
            credited: 2,
            name: "dmg_bullet".into(),
            amount: 3.0,
            time: 4.0,
            tail,
        }
    }

    fn empty(version: u32) -> Organization {
        let has = |from: u32| version >= from;
        Organization {
            updatable: Updatable { version: 1, id: 7 },
            version,
            layout: "herd_ambient_small".into(),
            slots: vec!["sheep_ewe".into()],
            members: Vec::new(),
            positions: vec![Position {
                index: -1,
                old: (2..=6).contains(&version).then_some(0),
                template: has(7).then(String::new),
                offset: [1.5, -2.0],
                replenished: has(1).then_some(0.0),
            }],
            leader: -1,
            morale: 1.0,
            formation: 0,
            desired_formation: has(3).then_some(1),
            old: (version == 0).then_some(0),
            fighting: has(4).then(|| Fighting {
                efficiency: 1.0,
                formation_aggressive: 0,
                aggressive: 1,
                damage: damage(DamageTail::Byte(2)),
            }),
            level: has(5).then_some(1.0),
            time: has(6).then_some(0.0),
            position: has(8).then_some([10.0, 20.0]),
            hq: has(9).then_some(0),
            transport: has(10).then_some(0),
        }
    }

    #[test]
    fn round_trips_each_version() {
        // World version 16 keeps a byte at the end of each damage.
        for version in 0..=Organization::MAX_VERSION {
            let org = empty(version);
            let mut w = Writer::in_world(16);
            org.write(&mut w).unwrap();
            let mut cur = Cursor::in_world(&w.buf, 16);
            assert_eq!(Organization::parse(&mut cur).unwrap(), org);
            assert!(cur.at_end(), "version {version}");
        }
        let mut wrong = empty(8);
        wrong.hq = Some(3);
        assert!(
            wrong.write(&mut Writer::in_world(16)).is_err(),
            "no hq in v8"
        );
    }

    #[test]
    fn round_trips_elements() {
        for (version, world_version, tail) in [
            (3, 20, DamageTail::Words([5, 6])),
            (3, 18, DamageTail::Word(5)),
            (3, 10, DamageTail::None),
        ] {
            let element = ElementState {
                version,
                updatable: Some(Updatable { version: 1, id: 9 }),
                old: None,
                damages: Some(vec![damage(tail)]),
            };
            let mut w = Writer::in_world(world_version);
            element.write(&mut w).unwrap();
            let mut cur = Cursor::in_world(&w.buf, world_version);
            assert_eq!(ElementState::parse(&mut cur).unwrap(), element);
            assert!(cur.at_end());
            assert!(
                element.write(&mut Writer::in_world(16)).is_err(),
                "a tail world version 16 doesn't have"
            );
        }
        let old = ElementState {
            version: 0,
            updatable: None,
            old: Some(1),
            damages: None,
        };
        let mut w = Writer::default();
        old.write(&mut w).unwrap();
        assert_eq!(w.buf, [0, 0, 0, 0, 1]);
    }
}
