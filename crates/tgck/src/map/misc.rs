//! The small sections: MAP, DENIZEN_GROUPS and MISC_DATA, laid out as
//! [`rmp.ksy`] specifies.
//!
//! [`rmp.ksy`]: ../../../../docs/formats/rmp.ksy

use super::{SectionCodec, SectionName};
use crate::{Context, Cursor, Result, Writer, check_version};

/// The MAP section: the map resource's data version.
impl SectionCodec for u32 {
    const SECTION: SectionName = SectionName::Map;

    fn parse(data: &[u8], ctx: Context) -> Result<Self> {
        Cursor::whole_in(data, "MAP", ctx, |cur| cur.version("map data", 0..=0))
    }

    fn to_bytes(&self, _: Context) -> Result<Vec<u8>> {
        Ok(self.to_le_bytes().to_vec())
    }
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

    fn check_world(world_version: u32) -> Result<u32> {
        check_version(
            "MISC_DATA world",
            world_version,
            Self::MIN_WORLD_VERSION..=u32::MAX,
        )
    }
}

impl SectionCodec for MiscData {
    const SECTION: SectionName = SectionName::MiscData;
    const IN_WORLD: bool = true;

    fn parse(data: &[u8], ctx: Context) -> Result<Self> {
        let world_version = Self::check_world(ctx.world_version())?;
        Cursor::whole_in(data, "MISC_DATA", ctx, |cur| {
            Ok(MiscData {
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
            })
        })
    }

    fn to_bytes(&self, ctx: Context) -> Result<Vec<u8>> {
        let world_version = Self::check_world(ctx.world_version())?;
        let mut w = Writer::new_in(ctx);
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
        w.optional(
            world_version >= Self::GAME_COUNTER_WORLD_VERSION,
            "game_counter",
            self.game_counter,
            |w, counter| {
                w.flagged(counter, |w, counter| {
                    w.f32(counter.start_time);
                    w.f32(counter.duration);
                })
            },
        )?;
        Ok(w.buf)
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
            let bytes = misc.to_bytes(Context::world(world_version, false)).unwrap();
            assert_eq!(
                MiscData::parse(&bytes, Context::world(world_version, false)).unwrap(),
                misc
            );
        }
        let mut no_counter = misc(COUNTER);
        no_counter.game_counter = Some(None);
        let bytes = no_counter.to_bytes(Context::world(COUNTER, false)).unwrap();
        assert_eq!(bytes.last(), Some(&0));
        assert_eq!(
            MiscData::parse(&bytes, Context::world(COUNTER, false)).unwrap(),
            no_counter
        );
    }

    #[test]
    fn lays_out_misc_data() {
        // As in the snowy maps of world version 27.
        let mut want = vec![0; 8];
        want.extend(string("snow"));
        want.extend([0; 4]);
        let misc = MiscData::parse(&want, Context::world(27, false)).unwrap();
        assert_eq!(misc.active_weather, "snow");
        assert_eq!(misc.ui_script_listens, Some(vec![]));
        assert_eq!(misc.game_counter, None);
        assert_eq!(misc.to_bytes(Context::world(27, false)).unwrap(), want);
    }

    #[test]
    fn refuses_what_the_version_lacks() {
        assert!(
            misc(COUNTER)
                .to_bytes(Context::world(COUNTER - 1, false))
                .is_err()
        );
        assert!(
            misc(LISTENS - 1)
                .to_bytes(Context::world(LISTENS, false))
                .is_err()
        );
        let bytes = misc(LISTENS - 1)
            .to_bytes(Context::world(LISTENS - 1, false))
            .unwrap();
        assert!(
            MiscData::parse(&bytes, Context::world(LISTENS, false)).is_err(),
            "too short"
        );
        assert!(
            MiscData::parse(&bytes, Context::world(17, false)).is_err(),
            "not read from MISC_DATA"
        );
    }

    #[test]
    fn reads_small_sections() {
        assert_eq!(u32::parse(&[0; 4], Context::default()).unwrap(), 0);
        assert!(u32::parse(&[1, 0, 0, 0], Context::default()).is_err());
        assert!(u32::parse(&[0; 5], Context::default()).is_err());
    }
}
