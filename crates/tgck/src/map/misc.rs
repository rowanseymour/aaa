//! The small sections: MAP, DENIZEN_GROUPS and MISC_DATA, laid out as
//! [`rmp.ksy`] specifies.
//!
//! [`rmp.ksy`]: https://github.com/rowanseymour/aaa/blob/main/docs/formats/rmp.ksy

use crate::{Cursor, Error, Result, Writer, check_version};

/// Reads the MAP section.
pub(super) fn parse_data_version(data: &[u8]) -> Result<u32> {
    let mut cur = Cursor::new(data);
    let version = cur.version("map data", 0..=0)?;
    cur.finish("MAP")?;
    Ok(version)
}

/// Reads DENIZEN_GROUPS as [`super::Map::denizen_groups`] describes.
pub(super) fn parse_denizen_groups(data: &[u8]) -> Result<()> {
    let mut cur = Cursor::new(data);
    match cur.u32()? {
        0 => cur.finish("DENIZEN_GROUPS"),
        n => Err(Error::Corrupt(format!(
            "{n} denizen groups; their layout isn't decoded"
        ))),
    }
}

/// The DENIZEN_GROUPS section holding no groups.
pub(super) fn write_denizen_groups() -> Vec<u8> {
    0u32.to_le_bytes().to_vec()
}

/// The MISC_DATA section, the `misc_data` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct MiscData {
    pub used_names: Vec<UsedName>,
    pub pre_cutscene_game_speed: f32,
    pub active_weather: String,
    /// Set by the `effect_ui_script_listen` effect.
    pub ui_script_listens: Option<Vec<String>>,
    /// `Some(None)` where the world version has a counter but none is set.
    pub game_counter: Option<Option<GameCounter>>,
}

/// One of MISC_DATA's `used_names`.
#[derive(Debug, Clone, PartialEq)]
pub struct UsedName {
    pub name_list: String,
    pub index: u32,
}

/// The `game_counter` of `rmp.ksy`, which the `game_counter_show` effect
/// shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GameCounter {
    pub start_time: f32,
    pub duration: f32,
}

impl MiscData {
    /// The first world version whose MISC_DATA the game reads from the
    /// section; older ones read it from wherever the stream happens to be.
    const MIN_WORLD_VERSION: u32 = 18;
    const UI_SCRIPT_LISTENS_WORLD_VERSION: u32 = 24;
    const GAME_COUNTER_WORLD_VERSION: u32 = 28;

    pub fn parse(data: &[u8], world_version: u32) -> Result<Self> {
        check_version(
            "MISC_DATA world",
            world_version,
            Self::MIN_WORLD_VERSION..=u32::MAX,
        )?;
        let mut cur = Cursor::new(data);
        let cur = &mut cur;
        let misc = MiscData {
            used_names: cur.list(|cur| {
                Ok(UsedName {
                    name_list: cur.string()?,
                    index: cur.u32()?,
                })
            })?,
            pre_cutscene_game_speed: cur.f32()?,
            active_weather: cur.string()?,
            ui_script_listens: cur.optional(
                world_version >= Self::UI_SCRIPT_LISTENS_WORLD_VERSION,
                Cursor::strings,
            )?,
            game_counter: cur.optional(
                world_version >= Self::GAME_COUNTER_WORLD_VERSION,
                GameCounter::parse,
            )?,
        };
        cur.finish("MISC_DATA")?;
        Ok(misc)
    }

    pub fn to_bytes(&self, world_version: u32) -> Result<Vec<u8>> {
        check_version(
            "MISC_DATA world",
            world_version,
            Self::MIN_WORLD_VERSION..=u32::MAX,
        )?;
        let mut w = Writer::default();
        w.list("used names", &self.used_names, |w, used| {
            w.string(&used.name_list)?;
            w.u32(used.index);
            Ok(())
        })?;
        w.f32(self.pre_cutscene_game_speed);
        w.string(&self.active_weather)?;
        w.optional(
            world_version >= Self::UI_SCRIPT_LISTENS_WORLD_VERSION,
            "ui_script_listens",
            self.ui_script_listens.as_deref(),
            |w, v| w.strings("ui script listens", v),
        )?;
        w.optional_plain(
            world_version >= Self::GAME_COUNTER_WORLD_VERSION,
            "game_counter",
            self.game_counter,
            |w, counter| {
                w.u8(counter.is_some().into());
                if let Some(counter) = counter {
                    w.f32(counter.start_time);
                    w.f32(counter.duration);
                }
            },
        )?;
        Ok(w.0)
    }
}

impl GameCounter {
    /// Reads one if the presence byte says there is one.
    fn parse(cur: &mut Cursor) -> Result<Option<Self>> {
        if !cur.bool("game counter presence")? {
            return Ok(None);
        }
        Ok(Some(GameCounter {
            start_time: cur.f32()?,
            duration: cur.f32()?,
        }))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::tests::string;

    pub(in crate::map) fn misc(world_version: u32) -> MiscData {
        MiscData {
            used_names: vec![UsedName {
                name_list: "names_usa_soldier".into(),
                index: 3,
            }],
            pre_cutscene_game_speed: 1.0,
            active_weather: "snow_light".into(),
            ui_script_listens: (world_version >= MiscData::UI_SCRIPT_LISTENS_WORLD_VERSION)
                .then(|| vec!["on_close".into()]),
            game_counter: (world_version >= MiscData::GAME_COUNTER_WORLD_VERSION).then_some(Some(
                GameCounter {
                    start_time: 12.5,
                    duration: 300.0,
                },
            )),
        }
    }

    const LISTENS: u32 = MiscData::UI_SCRIPT_LISTENS_WORLD_VERSION;
    const COUNTER: u32 = MiscData::GAME_COUNTER_WORLD_VERSION;

    #[test]
    fn round_trips_misc_data() {
        for world_version in [LISTENS - 1, LISTENS, COUNTER] {
            let misc = misc(world_version);
            let bytes = misc.to_bytes(world_version).unwrap();
            assert_eq!(MiscData::parse(&bytes, world_version).unwrap(), misc);
        }
        let mut no_counter = misc(COUNTER);
        no_counter.game_counter = Some(None);
        let bytes = no_counter.to_bytes(COUNTER).unwrap();
        assert_eq!(bytes.last(), Some(&0));
        assert_eq!(MiscData::parse(&bytes, COUNTER).unwrap(), no_counter);
    }

    #[test]
    fn lays_out_misc_data() {
        // As in the snowy maps of world version 27.
        let mut want = vec![0; 8];
        want.extend(string("snow"));
        want.extend([0; 4]);
        let misc = MiscData::parse(&want, 27).unwrap();
        assert_eq!(misc.active_weather, "snow");
        assert_eq!(misc.ui_script_listens, Some(vec![]));
        assert_eq!(misc.game_counter, None);
        assert_eq!(misc.to_bytes(27).unwrap(), want);
    }

    #[test]
    fn refuses_what_the_version_lacks() {
        assert!(misc(COUNTER).to_bytes(COUNTER - 1).is_err());
        assert!(misc(LISTENS - 1).to_bytes(LISTENS).is_err());
        let bytes = misc(LISTENS - 1).to_bytes(LISTENS - 1).unwrap();
        assert!(MiscData::parse(&bytes, LISTENS).is_err(), "too short");
        assert!(
            MiscData::parse(&bytes, 17).is_err(),
            "not read from MISC_DATA"
        );
    }

    #[test]
    fn reads_small_sections() {
        assert_eq!(parse_data_version(&[0; 4]).unwrap(), 0);
        assert!(parse_data_version(&[1, 0, 0, 0]).is_err());
        assert!(parse_data_version(&[0; 5]).is_err());
        assert!(parse_denizen_groups(&write_denizen_groups()).is_ok());
        assert!(parse_denizen_groups(&[1, 0, 0, 0]).is_err());
    }
}
