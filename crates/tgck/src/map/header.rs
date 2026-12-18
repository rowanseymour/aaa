//! MAP_HEADER, what a map offers before it's loaded, and RULES, laid out as
//! [`rmp.ksy`] specifies.
//!
//! [`rmp.ksy`]: ../../../../docs/formats/rmp.ksy

use super::{SectionCodec, SectionName};
use crate::{Context, Cursor, Error, Result, Writer};

/// The MAP_HEADER section, the `map_header` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct MapHeader {
    pub version: u32,
    pub rules: WorldRules,
    pub parameters: WorldParameters,
    pub header_version: u32,
    pub checksum: u32,
    pub name: String,
    /// In a saved game, the text `name` stood for, as for every string id
    /// shown to the player.
    pub name_text: Option<String>,
    pub description: String,
    pub description_text: Option<String>,
    pub size: Option<[f32; 2]>,
    pub build: f32,
    pub version_number: u32,
    pub app_version: String,
    pub app_id: String,
    pub edition: String,
    pub unused: u8,
    pub path: String,
    pub campaign: String,
    pub campaign_mission: Option<i32>,
    pub saved: u64,
    pub players: Vec<Player>,
    pub creator: WorldCreator,
}

/// A `world_rules` of `rmp.ksy`, as the RULES section and the headers hold.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldRules {
    pub map_type: u32,
    pub game_type: String,
    pub rules: Vec<Rule>,
}

/// A `rule` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub name: String,
    pub locked: bool,
    pub value: RuleValue,
}

/// A [`Rule`]'s value, as its type decides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RuleValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Choice(u32),
}

/// A `world_parameters` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldParameters {
    pub version: u32,
    pub teams: Vec<TeamSetup>,
    pub kingdoms: Vec<KingdomSetup>,
}

/// A `team_setup` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamSetup {
    pub name: String,
    pub display_name: String,
    pub display_text: Option<String>,
}

/// A `kingdom_setup` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct KingdomSetup {
    pub name: String,
    pub independent: bool,
    pub nation: String,
    pub faction: String,
    pub color: String,
    pub handicap: String,
    pub display_name: String,
    pub display_text: Option<String>,
    pub color_markup: Option<String>,
    pub ai: String,
    pub required: bool,
    pub playable: bool,
    pub team: String,
    pub objectives: Vec<String>,
    pub technologies: Vec<String>,
    pub merge_into: String,
    pub actors: Vec<String>,
    pub removed: bool,
    pub ai_controlled: bool,
    pub resources: Option<Vec<(String, f32)>>,
}

/// A present `player` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub ai: bool,
    pub kingdom: String,
    pub name: String,
    pub local: Option<bool>,
}

/// The `world_creator` of `rmp.ksy`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldCreator {
    pub rules: WorldRules,
    pub parameters: WorldParameters,
    pub size: [f32; 2],
    pub biome: String,
    pub weather: String,
    pub seed: u32,
}

const CREATOR_CLASS: &str = "KKC_WorldCreator";

impl WorldRules {
    /// Whether these are a saved game's rather than a map's, which only
    /// MAP_HEADER's copy says.
    pub fn saved_game(&self) -> bool {
        matches!(self.map_type, 2 | 4 | 5 | 6)
    }
}

impl MapHeader {
    /// Its version and rules, which open the section.
    pub(crate) fn read_start(cur: &mut Cursor) -> Result<(u32, WorldRules)> {
        Ok((cur.version("map header", 4..=7)?, WorldRules::read(cur)?))
    }
}

impl SectionCodec for MapHeader {
    const SECTION: SectionName = SectionName::MapHeader;

    fn parse(data: &[u8], ctx: Context) -> Result<Self> {
        Cursor::whole_in(data, "MAP_HEADER", ctx, |cur| {
            let (version, rules) = Self::read_start(cur)?;
            cur.ctx.saved = rules.saved_game();
            let parameters = WorldParameters::parse(cur)?;
            let header_version = cur.u32()?;
            let checksum = cur.u32()?;
            let name = cur.string()?;
            let name_text = cur.shown(&name)?;
            let description = cur.string()?;
            let description_text = cur.shown(&description)?;
            Ok(MapHeader {
                version,
                rules,
                parameters,
                header_version,
                checksum,
                name,
                name_text,
                description,
                description_text,
                size: cur.optional(version >= 7, Cursor::f32s)?,
                build: cur.f32()?,
                version_number: cur.u32()?,
                app_version: cur.string()?,
                app_id: cur.string()?,
                edition: cur.string()?,
                unused: cur.u8()?,
                path: cur.string()?,
                campaign: cur.string()?,
                campaign_mission: cur.optional(version >= 6, Cursor::i32)?,
                saved: cur.u64()?,
                players: {
                    let mut players = Vec::new();
                    while cur.bool("player presence")? {
                        players.push(Player {
                            ai: cur.bool("player ai")?,
                            kingdom: cur.string()?,
                            name: cur.string()?,
                            local: cur.optional(version >= 5, |cur| cur.bool("player local"))?,
                        });
                    }
                    players
                },
                creator: WorldCreator::parse(cur)?,
            })
        })
    }

    fn to_bytes(&self, ctx: Context) -> Result<Vec<u8>> {
        let mut w = Writer::new_in(ctx);
        let version = self.version;
        w.u32(version);
        self.rules.write(&mut w)?;
        self.parameters.write(&mut w)?;
        w.u32(self.header_version);
        w.u32(self.checksum);
        w.string(&self.name)?;
        w.shown(&self.name, self.name_text.as_deref())?;
        w.string(&self.description)?;
        w.shown(&self.description, self.description_text.as_deref())?;
        w.optional(version >= 7, "size", self.size, |w, size| w.f32s(&size))?;
        w.f32(self.build);
        w.u32(self.version_number);
        w.string(&self.app_version)?;
        w.string(&self.app_id)?;
        w.string(&self.edition)?;
        w.u8(self.unused);
        w.string(&self.path)?;
        w.string(&self.campaign)?;
        w.optional(
            version >= 6,
            "campaign_mission",
            self.campaign_mission,
            Writer::i32,
        )?;
        w.u64(self.saved);
        for player in &self.players {
            w.u8(1);
            w.bool(player.ai);
            w.string(&player.kingdom)?;
            w.string(&player.name)?;
            w.optional(version >= 5, "player local", player.local, Writer::bool)?;
        }
        w.u8(0);
        self.creator.write(&mut w)?;
        Ok(w.buf)
    }
}

impl SectionCodec for WorldRules {
    const SECTION: SectionName = SectionName::Rules;

    fn parse(data: &[u8], ctx: Context) -> Result<Self> {
        Cursor::whole_in(data, "RULES", ctx, Self::read)
    }

    fn to_bytes(&self, ctx: Context) -> Result<Vec<u8>> {
        let mut w = Writer::new_in(ctx);
        self.write(&mut w)?;
        Ok(w.buf)
    }
}

impl WorldRules {
    const VERSION: u32 = 4;

    pub(super) fn read(cur: &mut Cursor) -> Result<Self> {
        cur.expect("world rules version", Self::VERSION)?;
        let map_type = cur.u32()?;
        let game_type = cur.string()?;
        let rules = cur.list(|cur| {
            let name = cur.string()?;
            let locked = cur.bool("rule locked")?;
            let value = match cur.u32()? {
                0 => RuleValue::Bool(cur.bool("rule value")?),
                1 => RuleValue::Int(cur.i32()?),
                2 => RuleValue::Float(cur.f32()?),
                3 => RuleValue::Choice(cur.u32()?),
                t => return Err(Error::Corrupt(format!("rule {name:?} has type {t}"))),
            };
            Ok(Rule {
                name,
                locked,
                value,
            })
        })?;
        Ok(WorldRules {
            map_type,
            game_type,
            rules,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        w.u32(Self::VERSION);
        w.u32(self.map_type);
        w.string(&self.game_type)?;
        w.list("rules", &self.rules, |w, rule| {
            w.string(&rule.name)?;
            w.bool(rule.locked);
            match rule.value {
                RuleValue::Bool(v) => {
                    w.u32(0);
                    w.bool(v);
                }
                RuleValue::Int(v) => {
                    w.u32(1);
                    w.i32(v);
                }
                RuleValue::Float(v) => {
                    w.u32(2);
                    w.f32(v);
                }
                RuleValue::Choice(v) => {
                    w.u32(3);
                    w.u32(v);
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

impl WorldParameters {
    fn parse(cur: &mut Cursor) -> Result<Self> {
        let version = cur.version("world parameters", 11..=13)?;
        let teams = cur.list(|cur| {
            let name = cur.string()?;
            let display_name = cur.string()?;
            Ok(TeamSetup {
                name,
                display_text: cur.shown(&display_name)?,
                display_name,
            })
        })?;
        let kingdoms = cur.list(|cur| KingdomSetup::parse(cur, version))?;
        Ok(WorldParameters {
            version,
            teams,
            kingdoms,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        w.u32(self.version);
        w.list("teams", &self.teams, |w, team| {
            w.string(&team.name)?;
            w.string(&team.display_name)?;
            w.shown(&team.display_name, team.display_text.as_deref())
        })?;
        w.list("kingdoms", &self.kingdoms, |w, k| k.write(w, self.version))
    }
}

impl KingdomSetup {
    fn parse(cur: &mut Cursor, version: u32) -> Result<Self> {
        let name = cur.string()?;
        let independent = cur.bool("independent")?;
        let nation = cur.string()?;
        let faction = cur.string()?;
        let color = cur.string()?;
        let handicap = cur.string()?;
        let display_name = cur.string()?;
        Ok(KingdomSetup {
            name,
            independent,
            nation,
            faction,
            color,
            handicap,
            display_text: cur.shown(&display_name)?,
            display_name,
            color_markup: cur.optional(version >= 12, Cursor::string)?,
            ai: cur.string()?,
            required: cur.bool("required")?,
            playable: cur.bool("playable")?,
            team: cur.string()?,
            objectives: cur.strings()?,
            technologies: cur.strings()?,
            merge_into: cur.string()?,
            actors: cur.strings()?,
            removed: cur.bool("removed")?,
            ai_controlled: cur.bool("ai controlled")?,
            resources: cur.optional(version >= 13, |cur| cur.pairs(Cursor::f32))?,
        })
    }

    fn write(&self, w: &mut Writer, version: u32) -> Result<()> {
        w.string(&self.name)?;
        w.bool(self.independent);
        for s in [
            &self.nation,
            &self.faction,
            &self.color,
            &self.handicap,
            &self.display_name,
        ] {
            w.string(s)?;
        }
        w.shown(&self.display_name, self.display_text.as_deref())?;
        w.optional(
            version >= 12,
            "color_markup",
            self.color_markup.as_deref(),
            Writer::string,
        )?;
        w.string(&self.ai)?;
        w.bool(self.required);
        w.bool(self.playable);
        w.string(&self.team)?;
        w.strings("objectives", &self.objectives)?;
        w.strings("technologies", &self.technologies)?;
        w.string(&self.merge_into)?;
        w.strings("actors", &self.actors)?;
        w.bool(self.removed);
        w.bool(self.ai_controlled);
        w.optional(
            version >= 13,
            "resources",
            self.resources.as_deref(),
            |w, rs| w.pairs("resources", rs, Writer::f32),
        )
    }
}

impl WorldCreator {
    const VERSION: u32 = 3;

    fn parse(cur: &mut Cursor) -> Result<Self> {
        let class = cur.string()?;
        if class != CREATOR_CLASS {
            return Err(Error::Corrupt(format!("world creator class {class:?}")));
        }
        cur.expect("world creator version", Self::VERSION)?;
        Ok(WorldCreator {
            rules: WorldRules::read(cur)?,
            parameters: WorldParameters::parse(cur)?,
            size: cur.f32s()?,
            biome: cur.string()?,
            weather: cur.string()?,
            seed: cur.u32()?,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        w.string(CREATOR_CLASS)?;
        w.u32(Self::VERSION);
        self.rules.write(w)?;
        self.parameters.write(w)?;
        w.f32s(&self.size);
        w.string(&self.biome)?;
        w.string(&self.weather)?;
        w.u32(self.seed);
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn rules() -> WorldRules {
        WorldRules {
            map_type: 0,
            game_type: "NORMAL".into(),
            rules: vec![
                Rule {
                    name: "Multiplayer".into(),
                    locked: false,
                    value: RuleValue::Bool(true),
                },
                Rule {
                    name: "ResourceStockpileDefault".into(),
                    locked: true,
                    value: RuleValue::Float(500.0),
                },
                Rule {
                    name: "DifficultyLevel".into(),
                    locked: false,
                    value: RuleValue::Choice(1),
                },
            ],
        }
    }

    fn parameters(version: u32) -> WorldParameters {
        WorldParameters {
            version,
            teams: vec![TeamSetup {
                name: "team_0".into(),
                display_name: "team_0".into(),
                display_text: None,
            }],
            kingdoms: vec![KingdomSetup {
                name: "kingdom_0".into(),
                independent: false,
                nation: "nation_ger".into(),
                faction: "rommel".into(),
                color: "blue".into(),
                handicap: String::new(),
                display_name: "kingdom_0".into(),
                display_text: None,
                color_markup: (version >= 12).then(|| "<color=0,0.3,1>".into()),
                ai: "ger_sai".into(),
                required: true,
                playable: false,
                team: "team_0".into(),
                objectives: vec!["objective_0".into()],
                technologies: Vec::new(),
                merge_into: String::new(),
                actors: Vec::new(),
                removed: false,
                ai_controlled: true,
                resources: (version >= 13).then(|| vec![("money".into(), 250.0)]),
            }],
        }
    }

    pub(in crate::map) fn header(version: u32, parameters_version: u32) -> MapHeader {
        MapHeader {
            version,
            rules: rules(),
            parameters: parameters(parameters_version),
            header_version: version,
            checksum: 0,
            name: "map_name".into(),
            name_text: None,
            description: "map_description".into(),
            description_text: None,
            size: (version >= 7).then_some([448.0, 448.0]),
            build: 4250.0,
            version_number: 30100,
            app_version: "0.3.1.0".into(),
            app_id: "A&A".into(),
            edition: "Dev AA Dev".into(),
            unused: 0,
            path: "Maps/test.RMP".into(),
            campaign: String::new(),
            campaign_mission: (version >= 6).then_some(-1),
            saved: 0x01c4_a7e3_629f_3b0e,
            players: vec![Player {
                ai: false,
                kingdom: "kingdom_0".into(),
                name: "Player".into(),
                local: (version >= 5).then_some(true),
            }],
            creator: WorldCreator {
                rules: rules(),
                parameters: parameters(parameters_version),
                size: [448.0, 448.0],
                biome: "temperate_forest".into(),
                weather: "snow".into(),
                seed: 0xb846_ce0c,
            },
        }
    }

    #[test]
    fn round_trips_each_version() {
        for (version, parameters_version) in [(7, 13), (6, 12), (4, 11)] {
            let header = header(version, parameters_version);
            let bytes = header.to_bytes(Context::default()).unwrap();
            assert_eq!(
                MapHeader::parse(&bytes, Context::default()).unwrap(),
                header
            );
        }
    }

    #[test]
    fn reads_a_saved_games_text() {
        let mut header = header(7, 13);
        header.rules.map_type = 6;
        header.name_text = Some("Battle of El Alamein".into());
        header.description_text = Some("Hold the line.".into());
        for parameters in [&mut header.parameters, &mut header.creator.parameters] {
            parameters.teams[0].display_text = Some("Allies".into());
            parameters.kingdoms[0].display_text = Some("Germany".into());
        }
        let bytes = header.to_bytes(Context::default()).unwrap();
        assert_eq!(
            MapHeader::parse(&bytes, Context::default()).unwrap(),
            header
        );
        // The same bytes as a map's leave text over.
        header.rules.map_type = 0;
        assert!(
            MapHeader::parse(
                &header.to_bytes(Context::default()).unwrap(),
                Context::default()
            )
            .is_err()
        );
    }

    #[test]
    fn lays_out_rules() {
        let mut w = Writer::default();
        rules().write(&mut w).unwrap();
        let mut want = Writer::default();
        want.u32(4);
        want.u32(0);
        want.string("NORMAL").unwrap();
        want.u32(3);
        want.string("Multiplayer").unwrap();
        want.bytes(&[0, 0, 0, 0, 0, 1]);
        want.string("ResourceStockpileDefault").unwrap();
        want.bytes(&[1, 2, 0, 0, 0]);
        want.f32(500.0);
        want.string("DifficultyLevel").unwrap();
        want.bytes(&[0, 3, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(w.buf, want.buf);
        assert_eq!(
            rules().to_bytes(Context::default()).unwrap(),
            want.buf,
            "as RULES"
        );
        assert_eq!(
            WorldRules::parse(&want.buf, Context::default()).unwrap(),
            rules()
        );
        want.u8(0);
        assert!(
            WorldRules::parse(&want.buf, Context::default()).is_err(),
            "trailing byte"
        );
    }

    #[test]
    fn refuses_fields_the_version_lacks() {
        let mut header = header(6, 12);
        header.size = Some([1.0, 1.0]);
        assert!(header.to_bytes(Context::default()).is_err());
        let mut bytes = self::header(7, 13).to_bytes(Context::default()).unwrap();
        bytes.push(0);
        assert!(MapHeader::parse(&bytes, Context::default()).is_err());
    }
}
