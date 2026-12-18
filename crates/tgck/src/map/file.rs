//! A whole map, every section decoded, that writes itself back.

use std::fs;
use std::io::{Read, Seek};
use std::path::Path;

use super::flight::Sortie;
use super::{
    HeightMap, IdManager, Kingdoms, Map, MapHeader, MiscData, MountainHeightMap, Objectives,
    RestrictionGroups, SectionCodec, Sun, Team, Terrain, Thing, Triggers, Updatables, World,
    WorldRules, write_things,
};
use crate::container::{self, Section};
use crate::{Context, Error, Result};

/// Declares [`MapFile`] and [`SectionName`], and how [`Map::load`] and
/// [`MapFile::to_bytes`] read and write each section, from one entry per
/// section: the field that holds it, its type, and its variant and name.
///
/// An entry's type is read with [`Map::section`], or the [`Map`] accessor
/// named by `read`, and written as a [`SectionCodec`]; an entry `paired`
/// with an index section is a list of things, written by [`ThingPairs`].
/// Sections are read in the order of the entries, so that the first one a
/// broken map can't read is the one its error names.
macro_rules! map_file {
    ($(
        $(#[$doc:meta])*
        $field:ident: $ty:ty = $variant:ident $name:literal
            $(, read $read:ident)?
            $(, paired $index:ident $index_name:literal)?;
    )*) => {
        /// A section of a map, as [`MapFile`] decodes it.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(super) enum SectionName {
            $($variant, $($index,)?)*
        }

        impl SectionName {
            const ALL: &[SectionName] = &[$(SectionName::$variant, $(SectionName::$index,)?)*];

            pub(super) fn name(self) -> &'static str {
                match self {
                    $(
                        SectionName::$variant => $name,
                        $(SectionName::$index => $index_name,)?
                    )*
                }
            }
        }

        /// Every section of a map, decoded, each field holding what the
        /// [`Map`] accessor of its name reads. [`MapFile::to_bytes`] writes
        /// them back in the order and with the compression they were read
        /// with, so a map that's loaded and saved unchanged holds the same
        /// section payloads.
        #[derive(Debug, Clone)]
        pub struct MapFile {
            $($(#[$doc])* pub $field: $ty,)*
            /// The sections in file order, for their names and compression:
            /// those of the file it was read from, or [`MapFile::layout`]
            /// for a map made from scratch.
            pub sections: Vec<Section>,
        }

        impl<R: Read + Seek> Map<R> {
            /// Decodes every section; a section that isn't known is an
            /// error, so nothing is lost when the map is written back.
            pub fn load(&mut self) -> Result<MapFile> {
                let sections = self.sections().to_vec();
                if let Some(s) = sections.iter().find(|s| SectionName::of(&s.name).is_none()) {
                    return Err(Error::Corrupt(format!(
                        "section {:?} isn't decoded",
                        s.name
                    )));
                }
                Ok(MapFile {
                    $($field: in_section(
                        SectionName::$variant,
                        map_file!(@read self $($read)?),
                    )?,)*
                    sections,
                })
            }
        }

        impl MapFile {
            /// [`MapFile::section_bytes`], with the pairs of thing sections
            /// kept in `things` so that each pair is encoded once for both
            /// its sections.
            fn encode(&self, name: &str, things: &mut ThingPairs) -> Result<Vec<u8>> {
                let section = SectionName::of(name)
                    .ok_or_else(|| Error::Unwritable(format!("section {name:?}")))?;
                let ctx = Context::world(self.world.version, self.header.rules.saved_game());
                match section {
                    $(map_file!(@arm $variant $($index)?) => {
                        map_file!(@encode self, ctx, things, section, $field $variant $($index)?)
                    })*
                }
            }
        }
    };
    (@read $map:ident) => { $map.section() };
    (@read $map:ident $read:ident) => { $map.$read() };
    (@arm $variant:ident) => { SectionName::$variant };
    (@arm $variant:ident $index:ident) => { SectionName::$variant | SectionName::$index };
    (@encode $file:ident, $ctx:ident, $things:ident, $section:ident, $field:ident $variant:ident) => {
        $file.$field.to_bytes($ctx)
    };
    (@encode
        $file:ident, $ctx:ident, $things:ident, $section:ident,
        $field:ident $variant:ident $index:ident
    ) => {{
        let half = if $section == SectionName::$index { Half::Index } else { Half::Data };
        let listed = Listed::things(&$file.$field).ok_or_else(|| {
            Error::Unwritable(format!("{} without its things", $section.name()))
        })?;
        $things.take(SectionName::$variant, listed, half, $ctx)
    }};
}

map_file! {
    header: MapHeader = MapHeader "MAP_HEADER", read header;
    data_version: u32 = Map "MAP";
    world: World = World "GWORLD", read world;
    rules: WorldRules = Rules "RULES";
    terrain: Terrain = Terrain "TERRAIN";
    height_map: HeightMap = HeightMap "HEIGHT_MAP";
    mountain_height_map: MountainHeightMap = MountainHeightMap "MOUNTAIN_HEIGHT_MAP";
    ids: IdManager = Ids "IDMGR";
    restriction_groups: RestrictionGroups = RestrictionGroups "RESTRICTION_GROUPS";
    teams: Vec<Option<Team>> = Teams "TEAMS";
    objectives: Objectives = Objectives "OBJECTIVES";
    kingdoms: Kingdoms = Kingdoms "KINGDOMS";
    things: Vec<Thing> = Things "DYNAMIC_THINGS", read things,
        paired ThingsIndex "DYNAMIC_THINGS_INDEX";
    used_required_objects: Option<Vec<Thing>> = UsedRequiredObjects "USED_REQUIRED_OBJECTS",
        read used_required_objects, paired UsedRequiredObjectsIndex "USED_REQUIRED_OBJECTS_INDEX";
    triggers: Triggers = Triggers "TRIGGERS";
    sun: Sun = Sun "SUN";
    updatables: Updatables = Updatables "UPDATABLES";
    misc_data: MiscData = MiscData "MISC_DATA";
    /// DENIZEN_GROUPS: the sorties under way.
    sorties: Vec<Sortie> = DenizenGroups "DENIZEN_GROUPS";
    strings: String = Strings "MAPSTRINGS", read strings;
}

impl SectionName {
    /// The section `name` is, ignoring ASCII case as the container's lookups
    /// do.
    fn of(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|s| s.name().eq_ignore_ascii_case(name))
    }
}

impl MapFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Map::open(path)?.load()
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        Ok(fs::write(path, self.to_bytes()?)?)
    }

    /// The map as a `.rmp` file.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut things = ThingPairs::default();
        let payloads = self
            .sections
            .iter()
            .map(|s| self.encode(&s.name, &mut things))
            .collect::<Result<Vec<_>>>()?;
        let pairs: Vec<_> = self
            .sections
            .iter()
            .zip(payloads.iter().map(Vec::as_slice))
            .collect();
        let mut out = Vec::new();
        container::write(&mut out, &pairs)?;
        Ok(out)
    }

    /// A section's payload, encoded from what's decoded.
    pub fn section_bytes(&self, name: &str) -> Result<Vec<u8>> {
        self.encode(name, &mut ThingPairs::default())
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Every section a map has, in the order [`MapFile`] lists them, for one
    /// made from scratch: all compressed but MAP, which holds one word.
    pub fn layout() -> Vec<Section> {
        (SectionName::ALL.iter())
            .map(|s| Section {
                name: s.name().into(),
                offset: 0,
                stored_size: 0,
                unpacked_size: 0,
                flags: u32::from(*s != SectionName::Map),
                unknown: 0,
            })
            .collect()
    }

    /// Leaves the section `name` out when the map is written, as a saved
    /// game leaves out MAPSTRINGS.
    pub fn drop_section(&mut self, name: &str) {
        self.sections.retain(|s| !s.name.eq_ignore_ascii_case(name));
    }
}

/// A field of things that [`write_things`] saves as a pair of sections.
trait Listed {
    /// None where the map has no such list.
    fn things(&self) -> Option<&[Thing]>;
}

impl Listed for Vec<Thing> {
    fn things(&self) -> Option<&[Thing]> {
        Some(self)
    }
}

impl Listed for Option<Vec<Thing>> {
    fn things(&self) -> Option<&[Thing]> {
        self.as_deref()
    }
}

/// The pairs of thing sections a save has encoded, each by the section of
/// its data, and each half kept until its own section is written.
#[derive(Default)]
struct ThingPairs(Vec<(SectionName, Pair)>);

/// A pair's index and data sections.
type Pair = (Vec<u8>, Vec<u8>);

/// Which section of a pair [`write_things`] encodes.
#[derive(Clone, Copy)]
enum Half {
    Index,
    Data,
}

impl ThingPairs {
    /// One half of the pair whose data is in `section`, encoding `things`
    /// into it first if it hasn't been.
    fn take(
        &mut self,
        section: SectionName,
        things: &[Thing],
        half: Half,
        ctx: Context,
    ) -> Result<Vec<u8>> {
        let i = match self.0.iter().position(|(s, _)| *s == section) {
            Some(i) => i,
            None => {
                self.0.push((section, write_things(things, ctx)?));
                self.0.len() - 1
            }
        };
        let (index, data) = &mut self.0[i].1;
        Ok(std::mem::take(match half {
            Half::Index => index,
            Half::Data => data,
        }))
    }
}

/// `result`, its error naming `section`.
fn in_section<T>(section: SectionName, result: Result<T>) -> Result<T> {
    result.map_err(|e| match e {
        Error::Corrupt(why) => Error::Corrupt(format!("{}: {why}", section.name())),
        e => e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::tests::{
        height_section, sun_section, terrain_section, thing_record, things_sections,
    };
    use crate::map::{Objective, SCENERY, header, misc, players, triggers};
    use crate::tests::build_container;
    use std::io;

    const WORLD: u32 = 28;

    /// Every section a map has, encoded from small made-up values, as
    /// (name, payload, compressed).
    fn sections() -> Vec<(&'static str, Vec<u8>, bool)> {
        let mut mountain = height_section(3, 0);
        mountain.push(0);
        let (index, things) =
            things_sections(&[thing_record(SCENERY, "rock", 5, [1.0, 2.0, 0.0], &[])]);
        let (used_index, used) = things_sections(&[]);
        let objectives = Objectives {
            objectives: vec![Objective {
                name: "objective_0".into(),
                text: "objective_0".into(),
                text_shown: None,
                primary: true,
            }],
            next_number: 1,
        };
        let terrain = terrain_section(7, &[&[0; 8], &[1, 0, 0, 0, 1, 0, 0, 0], &[0; 8], &[0; 8]]);
        vec![
            ("MAP", vec![0; 4], false),
            (
                "MAP_HEADER",
                header::tests::header(7, 13)
                    .to_bytes(Context::default())
                    .unwrap(),
                true,
            ),
            (
                "GWORLD",
                players::tests::world(WORLD)
                    .to_bytes(Context::default())
                    .unwrap(),
                true,
            ),
            (
                "RULES",
                header::tests::header(7, 13)
                    .rules
                    .to_bytes(Context::default())
                    .unwrap(),
                true,
            ),
            ("TERRAIN", terrain, true),
            ("HEIGHT_MAP", height_section(3, 4), true),
            ("MOUNTAIN_HEIGHT_MAP", mountain, true),
            (
                "IDMGR",
                IdManager {
                    next_slot: 1,
                    generations: vec![0],
                }
                .to_bytes(Context::default())
                .unwrap(),
                true,
            ),
            ("RESTRICTION_GROUPS", vec![0; 12], true),
            (
                "TEAMS",
                Vec::<Option<Team>>::new()
                    .to_bytes(Context::default())
                    .unwrap(),
                true,
            ),
            (
                "OBJECTIVES",
                objectives.to_bytes(Context::default()).unwrap(),
                true,
            ),
            ("KINGDOMS", vec![0; 8], true),
            ("USED_REQUIRED_OBJECTS", used, true),
            ("USED_REQUIRED_OBJECTS_INDEX", used_index, true),
            ("DYNAMIC_THINGS", things, true),
            ("DYNAMIC_THINGS_INDEX", index, true),
            (
                "TRIGGERS",
                triggers::tests::triggers(5)
                    .to_bytes(Context::default())
                    .unwrap(),
                true,
            ),
            ("DENIZEN_GROUPS", 0u32.to_le_bytes().to_vec(), true),
            ("SUN", sun_section(2), true),
            ("UPDATABLES", updatables(), true),
            (
                "MISC_DATA",
                misc::tests::misc(WORLD)
                    .to_bytes(Context::world(WORLD, false))
                    .unwrap(),
                true,
            ),
            ("MAPSTRINGS", b"[strings]\n".to_vec(), true),
        ]
    }

    fn updatables() -> Vec<u8> {
        let queue = |slots| crate::map::UpdateQueue {
            current_slot: 0,
            slots: vec![Vec::new(); slots],
        };
        Updatables {
            count: 0,
            delayed: [queue(1), queue(1)],
            periodic: Some([queue(1), queue(1), queue(1)]),
        }
        .to_bytes(Context::world(WORLD, false))
        .unwrap()
    }

    fn file(sections: &[(&str, Vec<u8>, bool)]) -> Vec<u8> {
        let refs: Vec<_> = sections
            .iter()
            .map(|(n, p, c)| (*n, p.as_slice(), *c))
            .collect();
        build_container(&refs)
    }

    #[test]
    fn writes_back_what_it_reads() {
        let sections = sections();
        let bytes = file(&sections);
        let map = Map::new(io::Cursor::new(&bytes)).unwrap().load().unwrap();
        assert_eq!(map.things[0].head.template, "rock");
        assert_eq!(map.mountain_height_map.cutscene_mode, Some(false));
        assert_eq!(map.to_bytes().unwrap(), bytes, "laid out as read");
    }

    #[test]
    fn writes_edits() {
        let bytes = file(&sections());
        let mut map = Map::new(io::Cursor::new(&bytes)).unwrap().load().unwrap();
        map.things[0].head.position = [7.0, 8.0, 0.0];
        map.strings = "[strings]\nname_5 = \"Rock\"\n".into();
        let saved = map.to_bytes().unwrap();
        let again = Map::new(io::Cursor::new(&saved)).unwrap().load().unwrap();
        assert_eq!(again.things[0].head.position, [7.0, 8.0, 0.0]);
        assert_eq!(again.strings, map.strings);
        assert_eq!(again.to_bytes().unwrap(), saved);
    }

    #[test]
    fn a_map_made_from_scratch_has_every_section() {
        let bytes = file(&sections());
        let mut map = Map::new(io::Cursor::new(&bytes)).unwrap().load().unwrap();
        map.sections = MapFile::layout();
        let made = map.to_bytes().unwrap();
        let again = Map::new(io::Cursor::new(&made)).unwrap().load().unwrap();
        let names = |m: &MapFile| {
            m.sections()
                .iter()
                .map(|s| s.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&again), names(&map));
        assert_eq!(again.to_bytes().unwrap(), made);
    }

    #[test]
    fn ignores_the_case_of_section_names() {
        let mut sections = sections();
        let terrain = sections.iter_mut().find(|s| s.0 == "TERRAIN").unwrap();
        terrain.0 = "Terrain";
        let bytes = file(&sections);
        let map = Map::new(io::Cursor::new(&bytes)).unwrap().load().unwrap();
        assert_eq!(map.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn refuses_half_a_pair_of_sections() {
        for name in ["USED_REQUIRED_OBJECTS", "USED_REQUIRED_OBJECTS_INDEX"] {
            let mut sections = sections();
            sections.retain(|s| s.0 != name);
            let mut map = Map::new(io::Cursor::new(file(&sections))).unwrap();
            assert!(map.load().is_err(), "without {name}");
        }
    }

    #[test]
    fn refuses_what_it_cant_write_back() {
        let mut sections = sections();
        sections.push(("STATIC_THINGS", vec![0; 8], true));
        let mut map = Map::new(io::Cursor::new(file(&sections))).unwrap();
        assert!(map.load().is_err(), "a section it doesn't decode");

        sections.pop();
        let bytes = file(&sections);
        let mut map = Map::new(io::Cursor::new(&bytes)).unwrap().load().unwrap();
        map.mountain_height_map.cutscene_mode = None;
        assert!(map.to_bytes().is_err(), "the world version has the flag");
    }
}
