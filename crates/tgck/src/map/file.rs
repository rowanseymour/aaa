//! A whole map, every section decoded, that writes itself back.

use std::fs;
use std::io::{Read, Seek};
use std::path::Path;

use super::{
    CUTSCENE_WORLD_VERSION, HeightMap, IdManager, Kingdoms, Map, MapHeader, MiscData, Objectives,
    RestrictionGroups, SectionName, Sun, Team, Terrain, Thing, Triggers, Updatables, World,
    WorldRules, players, write_things,
};
use crate::container::{self, Section};
use crate::{Error, Result};

/// Every section of a map, decoded, each field holding what the [`Map`]
/// accessor of its name reads. [`MapFile::to_bytes`] writes them back in the
/// order and with the compression they were read with, so a map that's
/// loaded and saved unchanged holds the same section payloads.
#[derive(Debug, Clone)]
pub struct MapFile {
    pub header: MapHeader,
    pub data_version: u32,
    pub world: World,
    pub rules: WorldRules,
    pub terrain: Terrain,
    pub height_map: HeightMap,
    pub mountain_height_map: HeightMap,
    pub cutscene_mode: Option<bool>,
    pub ids: IdManager,
    pub restriction_groups: RestrictionGroups,
    pub teams: Vec<Option<Team>>,
    pub objectives: Objectives,
    pub kingdoms: Kingdoms,
    pub things: Vec<Thing>,
    pub used_required_objects: Option<Vec<Thing>>,
    pub triggers: Triggers,
    pub sun: Sun,
    pub updatables: Updatables,
    pub misc_data: MiscData,
    /// DENIZEN_GROUPS as bytes.
    pub denizen_groups: Vec<u8>,
    pub strings: String,
    /// The sections in file order, for their names and compression.
    sections: Vec<Section>,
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

    /// [`MapFile::section_bytes`], with the pairs of thing sections kept in
    /// `things` so that each pair is encoded once for both its sections.
    fn encode(&self, name: &str, things: &mut ThingPairs) -> Result<Vec<u8>> {
        let world_version = self.world.version;
        let mut used_required = |half| {
            let objects = self.used_required_objects.as_deref().ok_or_else(|| {
                Error::Unwritable(format!("{name} without used required objects"))
            })?;
            ThingPairs::take(&mut things.used_required, objects, half)
        };
        let section =
            SectionName::of(name).ok_or_else(|| Error::Unwritable(format!("section {name:?}")))?;
        Ok(match section {
            SectionName::Map => self.data_version.to_le_bytes().to_vec(),
            SectionName::MapHeader => self.header.to_bytes()?,
            SectionName::World => self.world.to_bytes()?,
            SectionName::Rules => self.rules.to_bytes()?,
            SectionName::Terrain => self.terrain.to_bytes()?,
            SectionName::HeightMap => self.height_map.to_bytes()?,
            SectionName::MountainHeightMap => {
                if self.cutscene_mode.is_some() != (world_version >= CUTSCENE_WORLD_VERSION) {
                    return Err(Error::Unwritable(format!(
                        "cutscene mode must be set exactly from world version {CUTSCENE_WORLD_VERSION}"
                    )));
                }
                super::write_mountain_height_map(&self.mountain_height_map, self.cutscene_mode)?
            }
            SectionName::Ids => self.ids.to_bytes()?,
            SectionName::RestrictionGroups => self.restriction_groups.to_bytes()?,
            SectionName::Teams => players::write_teams(&self.teams)?,
            SectionName::Objectives => self.objectives.to_bytes()?,
            SectionName::Kingdoms => self.kingdoms.to_bytes(world_version)?,
            SectionName::Things => ThingPairs::take(&mut things.things, &self.things, Half::Data)?,
            SectionName::ThingsIndex => {
                ThingPairs::take(&mut things.things, &self.things, Half::Index)?
            }
            SectionName::UsedRequiredObjects => used_required(Half::Data)?,
            SectionName::UsedRequiredObjectsIndex => used_required(Half::Index)?,
            SectionName::Triggers => self.triggers.to_bytes()?,
            SectionName::DenizenGroups => self.denizen_groups.clone(),
            SectionName::Sun => self.sun.to_bytes()?,
            SectionName::Updatables => self.updatables.to_bytes(world_version)?,
            SectionName::MiscData => self.misc_data.to_bytes(world_version)?,
            SectionName::Strings => super::write_strings(&self.strings)?,
        })
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Leaves the section `name` out when the map is written, as a saved
    /// game leaves out MAPSTRINGS.
    pub fn drop_section(&mut self, name: &str) {
        self.sections.retain(|s| !s.name.eq_ignore_ascii_case(name));
    }
}

/// The pairs of thing sections a save has encoded, each half kept until
/// its own section is written.
#[derive(Default)]
struct ThingPairs {
    things: Option<(Vec<u8>, Vec<u8>)>,
    used_required: Option<(Vec<u8>, Vec<u8>)>,
}

/// Which section of a pair [`write_things`] encodes.
#[derive(Clone, Copy)]
enum Half {
    Index,
    Data,
}

impl ThingPairs {
    /// One half of `pair`, encoding `things` into it first if it's empty.
    fn take(
        pair: &mut Option<(Vec<u8>, Vec<u8>)>,
        things: &[Thing],
        half: Half,
    ) -> Result<Vec<u8>> {
        let (index, data) = match pair {
            Some(pair) => pair,
            None => pair.insert(write_things(things)?),
        };
        Ok(std::mem::take(match half {
            Half::Index => index,
            Half::Data => data,
        }))
    }
}

impl<R: Read + Seek> Map<R> {
    /// Decodes every section; a section that isn't known is an error, so
    /// nothing is lost when the map is written back.
    pub fn load(&mut self) -> Result<MapFile> {
        let sections = self.sections().to_vec();
        if let Some(s) = sections.iter().find(|s| SectionName::of(&s.name).is_none()) {
            return Err(Error::Corrupt(format!(
                "section {:?} isn't decoded",
                s.name
            )));
        }
        let (mountain_height_map, cutscene_mode) =
            in_section(SectionName::MountainHeightMap, self.mountain_section())?;
        Ok(MapFile {
            header: in_section(SectionName::MapHeader, self.header())?,
            data_version: in_section(SectionName::Map, self.data_version())?,
            world: in_section(SectionName::World, self.world())?,
            rules: in_section(SectionName::Rules, self.rules())?,
            terrain: in_section(SectionName::Terrain, self.terrain())?,
            height_map: in_section(SectionName::HeightMap, self.height_map())?,
            mountain_height_map,
            cutscene_mode,
            ids: in_section(SectionName::Ids, self.ids())?,
            restriction_groups: in_section(
                SectionName::RestrictionGroups,
                self.restriction_groups(),
            )?,
            teams: in_section(SectionName::Teams, self.teams())?,
            objectives: in_section(SectionName::Objectives, self.objectives())?,
            kingdoms: in_section(SectionName::Kingdoms, self.kingdoms())?,
            things: in_section(SectionName::Things, self.things())?,
            used_required_objects: in_section(
                SectionName::UsedRequiredObjects,
                self.used_required_objects(),
            )?,
            triggers: in_section(SectionName::Triggers, self.triggers())?,
            sun: in_section(SectionName::Sun, self.sun())?,
            updatables: in_section(SectionName::Updatables, self.updatables())?,
            misc_data: in_section(SectionName::MiscData, self.misc_data())?,
            denizen_groups: in_section(SectionName::DenizenGroups, self.denizen_groups())?,
            strings: in_section(SectionName::Strings, self.strings())?,
            sections,
        })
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
                header::tests::header(7, 13).to_bytes().unwrap(),
                true,
            ),
            (
                "GWORLD",
                players::tests::world(WORLD).to_bytes().unwrap(),
                true,
            ),
            (
                "RULES",
                header::tests::header(7, 13).rules.to_bytes().unwrap(),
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
                .to_bytes()
                .unwrap(),
                true,
            ),
            ("RESTRICTION_GROUPS", vec![0; 12], true),
            ("TEAMS", players::write_teams(&[]).unwrap(), true),
            ("OBJECTIVES", objectives.to_bytes().unwrap(), true),
            ("KINGDOMS", vec![0; 8], true),
            ("USED_REQUIRED_OBJECTS", used, true),
            ("USED_REQUIRED_OBJECTS_INDEX", used_index, true),
            ("DYNAMIC_THINGS", things, true),
            ("DYNAMIC_THINGS_INDEX", index, true),
            (
                "TRIGGERS",
                triggers::tests::triggers(5).to_bytes().unwrap(),
                true,
            ),
            ("DENIZEN_GROUPS", 0u32.to_le_bytes().to_vec(), true),
            ("SUN", sun_section(2), true),
            ("UPDATABLES", updatables(), true),
            (
                "MISC_DATA",
                misc::tests::misc(WORLD).to_bytes(WORLD).unwrap(),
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
        .to_bytes(WORLD)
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
        assert_eq!(map.cutscene_mode, Some(false));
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
        map.cutscene_mode = None;
        assert!(map.to_bytes().is_err(), "the world version has the flag");
    }
}
