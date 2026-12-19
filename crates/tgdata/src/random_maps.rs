//! The random map setups: what the Random Map dialog offers, and the
//! settings a map is generated from, as `RandomMap/` gives them.

use std::collections::HashMap;
use std::sync::Arc;

use crate::strings::localized;
use crate::terrain::terrain_kind;
use crate::{GameData, Id, Strings, TerrainKind, defs};

/// The random map a lobby the player hosts starts on when it has nothing
/// else to: the setup, if one is named, the size if it offers that, and
/// the team setup as games advertise it, e.g. `4v4`.
#[derive(Debug, Clone, PartialEq)]
pub struct LobbyRandomMap {
    pub setup: Option<Id>,
    pub size: [f32; 2],
    pub teams: String,
}

/// A random map setup, such as France or Alaska.
#[derive(Debug, Clone, PartialEq)]
pub struct RandomMapSetup {
    pub id: Id,
    pub name: String,
    pub description: String,
    /// Whether the Random Map dialog offers it.
    pub listed: bool,
    pub biome: Option<Id>,
    /// The side, in metres, of the square map its numbers are for.
    pub reference_size: f32,
    /// The sizes it can be generated at, in the order offered.
    pub sizes: Vec<RandomMapSize>,
    /// The suns and weathers it picks one of, by id; a weather of `NONE`
    /// is none. Each may be listed more than once.
    pub suns: Vec<Id>,
    pub weathers: Vec<Id>,
    /// The most of the map water and mountains may cover, 0 to 1, where
    /// the setup sets its own.
    pub max_water: Option<f32>,
    pub max_mountain: Option<f32>,
    /// Whether the sides' start locations are spread out rather than put
    /// at each side's `starting_pos`.
    pub balanced: bool,
    /// How far apart the sides of a team want to start, in metres.
    pub team_distance: f32,
    /// The bumps and hollows put in its heights, in order.
    pub noise: Vec<HeightNoise>,
    /// The world rules it sets, in the order given.
    pub rules: Vec<RandomMapRule>,
    /// Its terrain brushes, in the order they're painted.
    pub brushes: Vec<TerrainBrush>,
    /// Its sides and independents, in the order given.
    pub kingdoms: Vec<RandomMapKingdom>,
    /// The groups of objects it places: actor groups in order, a group
    /// for every major side standing for one copy per side, then doodad
    /// groups.
    pub groups: Vec<ObjectGroup>,
    pub teams: Vec<(Id, String)>,
    pub heroes: RandomMapHeroes,
}

/// One of the sizes a [`RandomMapSetup`] can be generated at, in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RandomMapSize {
    pub width: f32,
    pub height: f32,
    /// How many sides it's meant for.
    pub recommended: (u32, u32),
}

/// A world rule a [`RandomMapSetup`] sets.
#[derive(Debug, Clone, PartialEq)]
pub struct RandomMapRule {
    pub id: Id,
    pub default: Option<String>,
    /// Whether the dialog offers it; one it doesn't is fixed.
    pub shown: bool,
}

/// How a [`TerrainBrush`] paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushKind {
    Blob,
    Streak,
}

/// One of a [`RandomMapSetup`]'s terrain brushes.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainBrush {
    pub kind: BrushKind,
    pub terrain: Id,
    /// The values its slider can take.
    pub range: [f32; 2],
    /// Whether it has a slider, rather than a value picked at random.
    pub shown: bool,
    /// Whether its slider can't be moved.
    pub locked: bool,
    /// Whether its value sets the other brushes of its terrain.
    pub override_same: bool,
    /// Whether it paints only its terrain's first variation.
    pub first_variation_only: bool,
    /// Where each of its blobs or strokes may start, one picked each time.
    pub attach: Vec<Attach>,
    /// How far from the edge or centre it starts, in metres; negative for
    /// the brush's own size.
    pub attach_range: f32,
    pub blob: BlobShape,
    pub streak: StreakShape,
}

/// Where a [`TerrainBrush`] starts on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attach {
    /// Anywhere.
    Anywhere,
    SouthWest,
    West,
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    Centre,
    /// One of the others but anywhere, drawn each time.
    Random,
}

impl Attach {
    /// The places [`Attach::Random`] picks among, in the order its draw
    /// counts them.
    pub const PLACES: [Attach; 9] = [
        Attach::SouthWest,
        Attach::West,
        Attach::NorthWest,
        Attach::North,
        Attach::NorthEast,
        Attach::East,
        Attach::SouthEast,
        Attach::South,
        Attach::Centre,
    ];

    fn named(name: &str) -> Option<Attach> {
        let found = match name.trim().to_ascii_uppercase().as_str() {
            "NONE" => Attach::Anywhere,
            "SOUTHWEST" => Attach::SouthWest,
            "WEST" => Attach::West,
            "NORTHWEST" => Attach::NorthWest,
            "NORTH" => Attach::North,
            "NORTHEAST" => Attach::NorthEast,
            "EAST" => Attach::East,
            "SOUTHEAST" => Attach::SouthEast,
            "SOUTH" => Attach::South,
            "CENTER" => Attach::Centre,
            "RANDOM" => Attach::Random,
            _ => return None,
        };
        Some(found)
    }
}

/// How a blob brush grows: see the random maps spec.
#[derive(Debug, Clone, PartialEq)]
pub struct BlobShape {
    /// The range its radius is drawn from, in metres.
    pub size: [f32; 2],
    pub consistency: f32,
    pub proximity: f32,
    pub fuzzy: f32,
    /// The direction it favours, unit length; none for one drawn per blob.
    pub bias: Option<[f32; 2]>,
    pub bias_factor: f32,
    pub micro: Option<MicroBlobs>,
}

/// The micro-blobs of a terrain's other variations a blob is sprinkled
/// with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MicroBlobs {
    /// How much of the blob they cover, each end within 0 to 1.
    pub ratio: [f32; 2],
    /// The range their radius is drawn from, in metres.
    pub size: [f32; 2],
    /// Whether they shape the ground as their blob does.
    pub affect_height: bool,
}

/// How a streak brush strokes: see the random maps spec.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreakShape {
    /// How many streaks a stroke has, fewest and most.
    pub count: [i32; 2],
    /// Each streak's length and width in metres, and its turn from the
    /// last in degrees, positive clockwise.
    pub length: [f32; 2],
    pub width: [f32; 2],
    pub angle: [f32; 2],
}

/// One set of bumps and hollows put in a random map's heights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeightNoise {
    /// How many, on a map `reference_size` square, and how that grows with
    /// the map's area.
    pub count: [f32; 2],
    pub reference_size: f32,
    pub area_factor: f32,
    /// Each one's radius in metres.
    pub size: [f32; 2],
    /// How far each moves the ground, in metres.
    pub offset: [f32; 2],
    /// The share that raise it rather than lower it.
    pub up: f32,
}
/// A group of objects a [`RandomMapSetup`] places.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectGroup {
    /// As the setup names it, with `_<side>` after it for a copy made for
    /// each major side.
    pub id: Id,
    /// The group as the setup writes it, which its setting is for.
    pub setting: Id,
    pub name: String,
    /// Whether it's an actor group rather than a doodad group.
    pub actor: bool,
    /// The values its slider can take, as for a terrain slider, and how
    /// its count grows with the map.
    pub range: [f32; 2],
    pub area_factor: f32,
    pub shown: bool,
    pub locked: bool,
    /// The fewest objects it may place, before scaling.
    pub least: f32,
    /// What's placed whatever its count.
    pub required: Vec<RequiredObject>,
    /// What its count is drawn from, each with its weight.
    pub objects: Vec<(Id, f32)>,
    /// Whether its objects are spread out over the map together.
    pub balanced: bool,
    /// The circle its spots are looked for in, if any.
    pub search: Option<Search>,
    /// How far apart its own objects must be, and want to be.
    pub spacing: [f32; 2],
    /// How strongly its objects are drawn to its side's start location.
    pub start_weight: f32,
    /// How far from other groups' objects its own must be, and want to
    /// be.
    pub restrictions: Vec<Restriction>,
    /// The side its objects belong to.
    pub side: Option<Id>,
    /// The hardest difficulty it's placed at; none for every one.
    pub difficulty: Option<Id>,
    /// What its objects are given.
    pub properties: Vec<Id>,
}

/// An object an [`ObjectGroup`] always places.
#[derive(Debug, Clone, PartialEq)]
pub struct RequiredObject {
    pub template: Id,
    /// Where it goes, in metres; none for wherever suits.
    pub position: Option<[f32; 2]>,
    /// How far a tile-locked object's snapping may move it.
    pub distance_max: f32,
}

/// The circle an [`ObjectGroup`] looks for spots in.
#[derive(Debug, Clone, PartialEq)]
pub struct Search {
    pub radius: f32,
    pub around: Around,
}

/// What a [`Search`] circle is centred on.
#[derive(Debug, Clone, PartialEq)]
pub enum Around {
    /// A side's start location.
    Side(Id),
    /// The middle of what a group has placed.
    Group(Id),
}

/// How far an [`ObjectGroup`]'s objects keep from those of other groups.
#[derive(Debug, Clone, PartialEq)]
pub struct Restriction {
    pub groups: Vec<Id>,
    pub least: f32,
    pub wanted: f32,
}

/// What a random map needs of an object template to place it.
#[derive(Debug, Clone, PartialEq)]
pub struct Placing {
    /// Whether it's an actor, rather than scenery.
    pub actor: bool,
    /// Whether it's scenery that stirs or topples as units pass.
    pub reactive: bool,
    /// Whether it's turned a random way.
    pub random_orientation: bool,
    pub axis_locked: bool,
    /// How strongly a side's start location is drawn to it.
    pub start_priority: i32,
    /// How likely it is to be scattered on a terrain, by terrain, with
    /// whether it's of that terrain's primary scenery; see
    /// [`Placing::weight`].
    pub weight: f32,
    pub biomes: Vec<PlacingBiome>,
    /// The weights of the aspects it's shown as one of at random, in
    /// order; empty for one that isn't.
    pub aspects: Vec<f32>,
    /// The least and most it's scaled by, one drawn as it's created.
    pub scale: [f32; 2],
}

/// A [`Placing`]'s weights on one biome.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacingBiome {
    pub biome: Id,
    pub weight: Option<f32>,
    pub terrains: Vec<(Id, Option<f32>, bool)>,
}

impl Placing {
    /// How likely it is to be scattered on `terrain` of `biome`, and
    /// whether it's of the terrain's primary scenery: the terrain's own
    /// weight if given, else the biome's, else the general one. A biome
    /// listed again, as a template adds to what it inherits, takes the
    /// later entry.
    pub fn weight(&self, biome: &Id, terrain: &Id) -> (f32, bool) {
        let Some(b) = self.biomes.iter().rfind(|b| b.biome == *biome) else {
            return (self.weight, false);
        };
        match b.terrains.iter().rfind(|(t, _, _)| t == terrain) {
            Some((_, Some(w), primary)) => (*w, *primary),
            Some((_, None, primary)) => (b.weight.unwrap_or(self.weight), *primary),
            None => (b.weight.unwrap_or(self.weight), false),
        }
    }
}

/// One of the sides or independents a [`RandomMapSetup`] makes.
#[derive(Debug, Clone, PartialEq)]
pub struct RandomMapKingdom {
    pub id: Id,
    pub name: String,
    pub independent: bool,
    /// Whether a person can play it.
    pub playable: bool,
    /// Whether it's made even with nobody playing it.
    pub required: bool,
    /// Where it starts when start locations aren't spread out, in metres
    /// on the setup's reference map.
    pub starting_pos: [f32; 2],
    /// Each fixed by the setup where given, else left to the lobby.
    pub team: Option<Id>,
    pub nation: Option<Id>,
    pub faction: Option<Id>,
    pub colour: Option<Id>,
    /// How it stands toward the sides each names, as the setup writes
    /// them: a name ending in `*` stands for every side whose id starts
    /// with the rest.
    pub relations: Vec<(String, Id)>,
}

/// How many heroes a [`RandomMapSetup`] gives every side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RandomMapHeroes {
    pub min: u32,
    pub max: u32,
    /// Whether the dialog offers the count.
    pub shown: bool,
}

/// A terrain as random maps paint it.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintedTerrain {
    pub name: String,
    pub kind: TerrainKind,
    /// Its variations, in the order it lists them, each with its weight.
    pub variations: Vec<(Id, f32)>,
    /// How steep a mountain's or water's sides may be, in metres up per
    /// metre across.
    pub max_slope: f32,
    /// How deep a water terrain is cut, in metres.
    pub max_depth: f32,
    /// How likely each tile is to get scenery, and that scenery to be of
    /// the terrain's primary sort.
    pub scenery: f32,
    pub primary_scenery: f32,
    /// Whether ships can cross it.
    pub water: bool,
    /// The effect put along its shores, if any, how far apart and how far
    /// out from the water's edge.
    pub shore_effect: Option<Id>,
    pub shore_spacing: f32,
    pub shore_offset: f32,
}

/// The game's settings for random maps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RandomMapRules {
    /// The lowest and highest the ground can be, and flat ground's height.
    pub elevation: [f32; 2],
    pub ground: f32,
    /// The side of a tile, in metres.
    pub tile: f32,
    /// How many times a whole map, and its placement, is tried.
    pub tries: u32,
    pub placement_tries: u32,
    /// The most of a map water and mountains cover, 0 to 1, where a setup
    /// doesn't say.
    pub max_water: f32,
    pub max_mountain: f32,
    pub balance: BalanceRules,
}

/// How markers are spread apart on a random map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalanceRules {
    pub iterations: u32,
    /// How many worse iterations, net, end it early.
    pub worse: u32,
    /// The step markers start with, and how much it changes by, in metres.
    pub step: f32,
    pub step_change: f32,
    /// The most objects a group may have to be dropped near the centre,
    /// and how near, as a share of the map's width.
    pub small_group: f32,
    pub search_share: f32,
}

impl GameData {
    /// The terrains random maps can paint, by id.
    pub fn painted_terrains(&self) -> Arc<HashMap<Id, PaintedTerrain>> {
        self.kept("painted_terrains", || {
            let strings = self.strings();
            let read: Vec<defs::Terrain> = self.read_all(
                |n| n.starts_with("terrain/") || n.starts_with("templates/"),
                "Terrain",
            );
            (read.into_iter())
                .filter_map(|t| painted(t, &strings))
                .collect()
        })
    }

    /// The terrains of a biome, in the order it lists them.
    pub fn biome_terrains(&self, biome: &Id) -> Vec<Id> {
        let found = self.biomes().into_iter().find(|(id, _)| id == biome);
        found.map(|(_, terrains)| terrains).unwrap_or_default()
    }

    /// Every biome, in load order, with the terrains it lists in order.
    pub fn biomes(&self) -> Vec<(Id, Vec<Id>)> {
        let read: Vec<defs::Biome> = self.read_all(
            |n| n.starts_with("terrain/") || n.starts_with("templates/"),
            "Biome",
        );
        (read.into_iter())
            .filter_map(|b| {
                let terrains = (b.terrain.into_iter())
                    .filter_map(|t| crate::not_null(t.terrain_ids))
                    .collect();
                Some((crate::not_null(b.ids)?, terrains))
            })
            .collect()
    }

    /// The game's settings for random maps, its own defaults where the
    /// data doesn't say.
    pub fn random_map_rules(&self) -> RandomMapRules {
        let bits = self.svar_or(|v| v.map_g_tile_resolution_bits, 1);
        RandomMapRules {
            elevation: [
                self.svar_or(|v| v.elevation_min, -10.0),
                self.svar_or(|v| v.elevation_max, 14.0),
            ],
            ground: self.svar_or(|v| v.elevation_default, 2.0),
            tile: (1u32 << bits.min(8)) as f32,
            tries: self.svar_or(|v| v.rmg_num_retries, 3),
            placement_tries: self.svar_or(|v| v.rmg_num_placement_retries, 3),
            max_water: self.svar_or(|v| v.rmc_max_percent_water, 0.15),
            max_mountain: self.svar_or(|v| v.rmc_max_percent_mountain, 0.15),
            balance: BalanceRules {
                iterations: self.svar_or(|v| v.rmg_balance_max_num_iterations, 120),
                worse: self.svar_or(|v| v.rmg_balance_max_num_worse_scores, 8),
                step: self.svar_or(|v| v.rmg_balance_marker_nudge_step, 2.0),
                step_change: self.svar_or(|v| v.rmg_balance_marker_nudge_step_delta, 2.0),
                small_group: self.svar_or(|v| v.rmg_balance_num_objects_in_small_group, 10.0),
                search_share: self.svar_or(|v| v.rmg_balance_search_map_percent, 0.2),
            },
        }
    }

    /// What random maps need to place each template, in the order the
    /// templates are defined.
    pub fn placings(&self) -> Vec<(Id, Placing)> {
        (self.definitions().things.iter())
            .map(|t| (t.id.clone(), placing(&t.thing, &t.lineage)))
            .collect()
    }

    /// What each random actor and random object is replaced by when a
    /// match starts: the templates naming it, in the order they're
    /// defined, each with its weight. Every random template is listed,
    /// those nothing names with none.
    pub fn random_things(&self) -> HashMap<Id, Vec<(Id, f32)>> {
        let things = &self.definitions().things;
        let mut out: HashMap<Id, Vec<(Id, f32)>> = (things.iter())
            .filter(|t| (t.lineage.iter()).any(|l| l == "randomactor" || l == "randomobject"))
            .map(|t| (t.id.clone(), Vec::new()))
            .collect();
        for t in things {
            let entries = (t.thing.random_actor.iter())
                .filter_map(|e| Some((crate::not_null(e.random_actor_ids.clone())?, e.weight)))
                .chain((t.thing.random_object.iter()).filter_map(|e| {
                    Some((crate::not_null(e.random_object_ids.clone())?, e.weight))
                }));
            for (random, weight) in entries {
                let list = out.entry(random).or_default();
                let weight = weight.unwrap_or(1.0);
                if weight > 0.0 {
                    list.push((t.id.clone(), weight));
                }
            }
        }
        out
    }

    /// The random map a lobby the player hosts falls back to, in a
    /// `multiplayer` game or not.
    pub fn lobby_random_map(&self, multiplayer: bool) -> LobbyRandomMap {
        type Vars = defs::AVars;
        let pick = |single: fn(&Vars) -> Option<f32>, multi: fn(&Vars) -> Option<f32>| {
            self.avar(if multiplayer { multi } else { single })
                .unwrap_or(0.0)
        };
        let width = pick(
            |v| v.staging_single_player_default_rmc_width,
            |v| v.staging_multi_player_default_rmc_width,
        );
        let height = pick(
            |v| v.staging_single_player_default_rmc_height,
            |v| v.staging_multi_player_default_rmc_height,
        );
        let (setup, teams) = match multiplayer {
            false => (
                self.avar(|v| v.staging_single_player_default_rmc_ids.clone()),
                self.avar(|v| v.staging_single_player_default_rmc_team_config.clone()),
            ),
            true => (
                self.avar(|v| v.staging_multi_player_default_rmc_ids.clone()),
                self.avar(|v| v.staging_multi_player_default_rmc_team_config.clone()),
            ),
        };
        LobbyRandomMap {
            setup,
            size: [width, height],
            teams: teams
                .filter(|t| !t.trim().is_empty())
                .unwrap_or("4v4".into()),
        }
    }

    /// The most team setups a lobby works out for a map.
    pub fn team_setups_listed(&self) -> usize {
        (self.avar(|v| v.multiplayer_team_configuration_visible_history)).unwrap_or(20)
    }

    /// The random map setups, in the order their files are read.
    pub fn random_map_setups(&self) -> Vec<RandomMapSetup> {
        let strings = self.strings();
        let files = self.parse_tgis(|n| n.starts_with("randommap/") || n.starts_with("templates/"));
        setups(&crate::scoped(&files), &strings)
    }
}

fn setups(files: &[crate::Scoped], strings: &Strings) -> Vec<RandomMapSetup> {
    let setups = files.iter().flat_map(|s| {
        s.root.blocks_of("RMC").filter_map(|b| {
            let order = brush_order(&s.templates.resolve(b));
            setup(s.deserialize(b)?, &order, strings)
        })
    });
    setups.collect()
}

/// The kinds of a setup's terrain brushes, in the order it writes them,
/// which is the order they're painted in: blobs and streaks interleaved.
fn brush_order(rmc: &tgi::Block) -> Vec<BrushKind> {
    let kinds = rmc.blocks().filter_map(|b| match b.kind()? {
        k if k.eq_ignore_ascii_case("TerrainBlob") => Some(BrushKind::Blob),
        k if k.eq_ignore_ascii_case("TerrainStreak") => Some(BrushKind::Streak),
        _ => None,
    });
    kinds.collect()
}

fn setup(r: defs::Rmc, order: &[BrushKind], strings: &Strings) -> Option<RandomMapSetup> {
    let id = crate::not_null(r.ids)?;
    let said = |key: Option<&String>| localized(strings, key.map(String::as_str));
    let sizes = r.mapsize.iter().filter_map(|s| {
        Some(RandomMapSize {
            width: s.width?,
            height: s.height?,
            recommended: (
                s.recommended_kingdoms_min.unwrap_or(0),
                s.recommended_kingdoms_max.unwrap_or(0),
            ),
        })
    });
    let rules = (r.rules.into_iter().flat_map(|r| r.rule)).filter_map(|rule| {
        Some(RandomMapRule {
            id: crate::not_null(rule.ids)?,
            default: rule.default,
            shown: rule.show_ui.unwrap_or(true),
        })
    });
    let mut blobs = r.terrainblob.into_iter();
    let mut streaks = r.terrainstreak.into_iter();
    let written = order.iter().filter_map(|&kind| {
        let brush = match kind {
            BrushKind::Blob => blobs.next(),
            BrushKind::Streak => streaks.next(),
        };
        Some((kind, brush?))
    });
    let brushes = written.filter_map(|(kind, b)| brush(kind, b));
    let kingdoms = r.kingdom.into_iter().filter_map(|k| {
        let id = crate::not_null(k.ids)?;
        Some(RandomMapKingdom {
            name: said(k.name.as_ref()).unwrap_or_else(|| id.to_string()),
            id,
            independent: k.independent.unwrap_or(false),
            playable: k.playable.unwrap_or(false),
            required: k.required.unwrap_or(false),
            starting_pos: k.starting_pos.unwrap_or_default(),
            team: crate::not_null(k.team),
            nation: crate::not_null(k.nation),
            faction: crate::not_null(k.faction),
            colour: crate::not_null(k.color),
            relations: (k.relation.into_iter())
                .filter_map(|r| Some((r.kingdom_ids?.trim().to_string(), r.relation?)))
                .collect(),
        })
    });
    let kingdoms: Vec<RandomMapKingdom> = kingdoms.collect();
    let groups = groups([&r.actorgroup, &r.doodadgroup], &kingdoms, strings);
    let teams = r.team.into_iter().filter_map(|t| {
        let id = crate::not_null(t.ids)?;
        let name = said(t.name.as_ref()).unwrap_or_else(|| id.to_string());
        Some((id, name))
    });
    let heroes = r.heroes.map_or(
        RandomMapHeroes {
            min: 0,
            max: 0,
            shown: true,
        },
        |h| RandomMapHeroes {
            min: h.random_heroes_min.unwrap_or(0),
            max: h.random_heroes_max.unwrap_or(0),
            shown: h.show_ui.unwrap_or(true),
        },
    );
    Some(RandomMapSetup {
        name: said(r.name.as_ref()).unwrap_or_else(|| id.to_string()),
        description: said(r.description.as_ref()).unwrap_or_default(),
        id,
        listed: r.list_in_staging.unwrap_or(true),
        biome: crate::not_null(r.biome),
        reference_size: r.reference_size.unwrap_or(256.0),
        sizes: sizes.collect(),
        suns: crate::listed(r.sun.as_deref()),
        weathers: crate::listed(r.weather.as_deref()),
        max_water: r.max_percent_water.filter(|&p| p >= 0.0),
        max_mountain: r.max_percent_mountain.filter(|&p| p >= 0.0),
        balanced: r.balanced_kingdoms.unwrap_or(true),
        team_distance: r.team_desired_distance.unwrap_or(96.0),
        noise: r.terrainnoise.iter().map(noise).collect(),
        rules: rules.collect(),
        brushes: brushes.collect(),
        kingdoms,
        groups,
        teams: teams.collect(),
        heroes,
    })
}

fn placing(t: &defs::Thing, lineage: &[String]) -> Placing {
    let placement = t.placement.as_ref();
    let biomes = (placement.into_iter().flat_map(|p| &p.biome)).filter_map(|b| {
        let terrains = (b.terrain.iter())
            .filter_map(|t| {
                let id = crate::not_null(t.ids.clone())?;
                Some((id, t.weight, t.primary_doodad.unwrap_or(false)))
            })
            .collect();
        Some(PlacingBiome {
            biome: crate::not_null(b.ids.clone())?,
            weight: b.weight,
            terrains,
        })
    });
    Placing {
        actor: lineage.iter().any(|l| l == "actor"),
        reactive: lineage.iter().any(|l| l == "dynamicdoodad"),
        random_orientation: t.has(|f| f.random_orientation),
        axis_locked: t.has(|f| f.axis_locked),
        start_priority: t.starting_location_priority.unwrap_or(0),
        aspects: (t.view.iter())
            .filter(|v| v.aspects_as_variations)
            .flat_map(|v| v.aspect.iter().map(|a| a.weight.unwrap_or(1.0)))
            .collect(),
        weight: placement.and_then(|p| p.weight).unwrap_or(-1.0),
        biomes: biomes.collect(),
        scale: [
            t.size.iter().find_map(|s| s.scale_min).unwrap_or(1.0),
            t.size.iter().find_map(|s| s.scale_max).unwrap_or(1.0),
        ],
    }
}

/// The setup's groups, those for every major side copied for each, with
/// spacing restrictions made out to the groups they name.
fn groups(
    [actors, doodads]: [&[defs::RmcGroup]; 2],
    kingdoms: &[RandomMapKingdom],
    strings: &Strings,
) -> Vec<ObjectGroup> {
    let majors: Vec<&Id> = (kingdoms.iter())
        .filter(|k| !k.independent)
        .map(|k| &k.id)
        .collect();
    let mut out: Vec<ObjectGroup> = Vec::new();
    let tagged = (actors.iter().map(|g| (true, g))).chain(doodads.iter().map(|g| (false, g)));
    for (actor, g) in tagged {
        let Some(id) = crate::not_null(g.ids.clone()) else {
            continue;
        };
        let every = actor && g.apply_to_all_major_kingdoms.unwrap_or(false);
        let sides: Vec<Option<Id>> = match every {
            true => majors.iter().map(|&k| Some(k.clone())).collect(),
            false => vec![crate::not_null(g.kingdom_ids.clone()).filter(|_| actor)],
        };
        for side in sides {
            let own = match (&side, every) {
                (Some(k), true) => Id::from(format!("{id}_{k}").as_str()),
                _ => id.clone(),
            };
            let mut group = group(g, actor, own, side, &out, strings);
            group.setting = id.clone();
            out.push(group);
        }
    }
    out
}

fn group(
    g: &defs::RmcGroup,
    actor: bool,
    id: Id,
    side: Option<Id>,
    above: &[ObjectGroup],
    strings: &Strings,
) -> ObjectGroup {
    let this = |named: &Option<Id>| {
        // data#words-ignore-case: unlike other words, only as written.
        crate::not_null(named.clone()).map(|n| match n.as_str() == "this" {
            true => None,
            false => Some(n),
        })
    };
    let radius = g.search_radius.unwrap_or(0.0);
    let around = match (
        this(&g.search_relative_kingdom_ids),
        this(&g.search_relative_group_ids),
    ) {
        (Some(k), _) => k.or_else(|| side.clone()).map(Around::Side),
        (None, Some(n)) => Some(Around::Group(n.unwrap_or_else(|| id.clone()))),
        (None, None) => None,
    };
    let search = around
        .filter(|_| radius > 0.0)
        .map(|around| Search { radius, around });
    let restrictions = (g.grouprestriction.iter())
        .filter_map(|r| {
            let named = r
                .group_ids
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())?;
            let groups = match named.strip_suffix('*') {
                Some(prefix) => (above.iter())
                    .filter(|a| crate::starts_with_ignore_case(a.id.as_str(), prefix))
                    .map(|a| a.id.clone())
                    .collect(),
                None => vec![Id::from(named)],
            };
            (!groups.is_empty()).then_some(())?;
            Some(Restriction {
                groups,
                least: r.proximity_min.unwrap_or(0.0),
                wanted: r.proximity_desired.unwrap_or(0.0),
            })
        })
        .collect();
    let required = (g.requiredobject.iter())
        .filter_map(|o| {
            let position = o.position.unwrap_or_default();
            Some(RequiredObject {
                template: crate::not_null(o.object_ids.clone())?,
                position: (position != [0.0, 0.0]).then_some(position),
                distance_max: o.distance_max.unwrap_or(0.0),
            })
        })
        .collect();
    let objects = (g.object.iter())
        .filter_map(|o| {
            let weight = o.weight.unwrap_or(0.0);
            (weight != 0.0).then_some((crate::not_null(o.object_ids.clone())?, weight))
        })
        .collect();
    ObjectGroup {
        setting: id.clone(),
        name: localized(strings, g.name.as_deref()).unwrap_or_else(|| id.to_string()),
        id,
        actor,
        range: g.range.unwrap_or_default(),
        area_factor: g.area_factor.unwrap_or(1.0),
        shown: g.show_ui.unwrap_or(true),
        locked: g.locked.unwrap_or(false),
        least: g.objects_min.unwrap_or(0.0),
        required,
        objects,
        balanced: g.balanced_placement.unwrap_or(false),
        search,
        spacing: [
            g.intraproximity_min.unwrap_or(0.0),
            g.intraproximity_desired.unwrap_or(0.0),
        ],
        start_weight: g.starting_location_weight.unwrap_or(100.0),
        restrictions,
        side,
        difficulty: crate::not_null(g.difficulty_level.clone()),
        properties: crate::listed(g.properties.as_deref()),
    }
}

fn painted(t: defs::Terrain, strings: &Strings) -> Option<(Id, PaintedTerrain)> {
    let id = crate::not_null(t.ids.clone())?;
    let variations = (t.variation.iter())
        .filter_map(|v| Some((crate::not_null(v.ids.clone())?, v.weight.unwrap_or(1.0))))
        .collect();
    let terrain = PaintedTerrain {
        name: localized(strings, t.name.as_deref()).unwrap_or_else(|| id.to_string()),
        kind: terrain_kind(&t),
        variations,
        max_slope: t.max_slope.unwrap_or(0.0),
        max_depth: t.max_depth.unwrap_or(0.0),
        scenery: t.doodad_frequency.unwrap_or(0.0),
        primary_scenery: t.primary_doodad_frequency.unwrap_or(0.0),
        water: t.water,
        shore_effect: crate::not_null(t.water_doodad_ids),
        shore_spacing: t.water_doodad_offset_parallel.unwrap_or(1.0),
        shore_offset: t.water_doodad_offset_perpendicular.unwrap_or(1.0),
    };
    Some((id, terrain))
}

fn brush(kind: BrushKind, b: defs::RmcTerrain) -> Option<TerrainBrush> {
    let attach = (b.attachto.as_deref().unwrap_or("NONE").split(','))
        .filter_map(Attach::named)
        .collect();
    let bias = b.dir_bias.unwrap_or_default();
    let length = bias[0].hypot(bias[1]);
    let micro = b.microblobs.map(|m| MicroBlobs {
        ratio: m.ratio_range.unwrap_or_default().map(|r| r.clamp(0.0, 1.0)),
        size: m.blob_size.unwrap_or_default(),
        affect_height: m.affect_height.unwrap_or(true),
    });
    Some(TerrainBrush {
        kind,
        terrain: crate::not_null(b.terrain_ids)?,
        range: b.range.unwrap_or_default(),
        shown: b.show_ui.unwrap_or(true),
        locked: b.locked.unwrap_or(false),
        override_same: b.override_same.unwrap_or(false),
        first_variation_only: b.paint_first_variation_only.unwrap_or(false),
        attach,
        attach_range: b.attach_range.unwrap_or(-1.0),
        blob: BlobShape {
            size: b.blob_size.unwrap_or([1.0, 3.0]),
            consistency: b.consistency.unwrap_or(0.0),
            proximity: b.proximity.unwrap_or(0.0),
            fuzzy: b.fuzzy_factor.unwrap_or(1.0),
            bias: (length > 0.0).then(|| bias.map(|c| c / length)),
            bias_factor: b.dir_bias_factor.unwrap_or(0.0),
            micro,
        },
        streak: StreakShape {
            count: [b.streaks_min.unwrap_or(0), b.streaks_max.unwrap_or(0)],
            length: b.length_range.unwrap_or([4.0, 8.0]),
            width: b.width_range.unwrap_or([4.0, 8.0]),
            angle: b.angle_range.unwrap_or([-30.0, 30.0]),
        },
    })
}

/// The defaults are the `NoiseData` template's.
fn noise(n: &defs::NoiseData) -> HeightNoise {
    HeightNoise {
        count: [
            n.terrain_noise_num_blobs_min.unwrap_or(90.0),
            n.terrain_noise_num_blobs_max.unwrap_or(120.0),
        ],
        reference_size: n.terrain_noise_reference_size.unwrap_or(128.0),
        area_factor: n.terrain_noise_area_factor.unwrap_or(0.5),
        size: [
            n.terrain_noise_blob_size_min.unwrap_or(40.0),
            n.terrain_noise_blob_size_max.unwrap_or(60.0),
        ],
        offset: [
            n.terrain_noise_offset_magnitude_min.unwrap_or(5.0),
            n.terrain_noise_offset_magnitude_max.unwrap_or(7.0),
        ],
        up: n.terrain_noise_up_frequency.unwrap_or(0.3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATES: &str = "\
[template RMCTerrain]\n{\n\tpoint2 range\n\tbool show_ui = true\n\tbool locked = false\n\
\tbool override_same = false\n\tstring terrain_ids\n}\n\
[template RMCTerrainBlob inherit=RMCTerrain]\n{\n}\n\
[template RMCTerrainStreak inherit=RMCTerrain]\n{\n}\n\
[template RMCKingdom]\n{\n\tstring IDS\n\tlocalized name\n\tbool independent = false\n\
\tstring team = null\n\tstring color = null\n}\n\
[template RMCKingdomMajor inherit=RMCKingdom]\n{\n\tbool playable = false\n}\n\
[template RMC]\n{\n\tstring IDS\n\tlocalized name\n\tlocalized description\n\
\tbool list_in_staging = true\n\tfixed reference_size = 256\n\tstring biome\n\
\t[list MapSize]\n\t{\n\t\tfixed width\n\t\tfixed height\n\
\t\tint recommended_kingdoms_min\n\t\tint recommended_kingdoms_max\n\t}\n\
\t[Rules]\n\t{\n\t\tstring game_type\n\t\t[list Rule]\n\t\tstring ids\n\
\t\tstring default\n\t\tbool show_ui = true\n\t}\n\
\t[list TerrainBlob template=RMCTerrainBlob]\n\
\t[list TerrainStreak template=RMCTerrainStreak]\n\
\t[list Kingdom template=RMCKingdom]\n\
\t[Heroes]\n\t{\n\t\tint random_heroes_min = 0\n\t\tint random_heroes_max = 0\n\
\t\tbool show_ui = true\n\t}\n}\n\
[Template AARMC template=RMC]\n{\n\treference_size = 320\n\
\t[Rules]\n\t{\n\t\tgame_type = PLAYABLE\n\t\t[Rule]\n\t\tids = difficultylevel\n\
\t\tdefault = MEDIUM\n\t\tshow_ui = false\n\t}\n\
\t[Kingdom Template=RMCKingdomMajor]\n\t{\n\t\tIDS = side01\n\t\tname = \"#side01\"\n\
\t\tcolor = blue\n\t\tplayable = true\n\t}\n\
\t[MapSize]\n\twidth = 320\n\theight = 320\n\trecommended_kingdoms_min = 2\n\
\trecommended_kingdoms_max = 4\n\
\t[Heroes]\n\tshow_ui = false\n}\n\
[Template GrassBlob Template=RMCTerrainBlob]\n{\n\trange = 0,20\n\
\toverride_same = true\n\tterrain_ids = temperate_grass\n}\n\
[Template MountainStreak Template=RMCTerrainStreak]\n{\n\trange = 1,5\n\
\tshow_ui = false\n\tterrain_ids = temperate_mountain\n}\n";

    fn read(text: &str) -> Vec<RandomMapSetup> {
        let files = [
            ("t.tgi".to_string(), tgi::parse(TEMPLATES)),
            ("r.tgi".to_string(), tgi::parse(text)),
        ];
        let strings: Strings = [
            ("france".to_string(), "France".to_string()),
            ("side01".to_string(), "Side 1".to_string()),
        ]
        .into_iter()
        .collect();
        setups(&crate::scoped(&files), &strings)
    }

    #[test]
    fn setups_take_what_their_templates_give_with_brushes_in_written_order() {
        let text = "[RMC template=AARMC]\n{\n\tIDS = rmc_france\n\tname = \"#france\"\n\
                    \tdescription = \"\"\n\
                    \tbiome = temperate_grassland\n\
                    \t[TerrainBlob Template=GrassBlob]\n\
                    \t[TerrainStreak Template=MountainStreak]\n\
                    \t[TerrainBlob Template=GrassBlob]\n}\n";
        let setups = read(text);
        let [france] = &setups[..] else {
            panic!("{setups:?}");
        };
        assert_eq!(france.id, Id::from("rmc_france"));
        assert_eq!(france.name, "France");
        assert!(france.listed);
        assert_eq!(france.reference_size, 320.0);
        assert_eq!(france.biome, Some(Id::from("temperate_grassland")));
        assert_eq!(
            france.sizes,
            [RandomMapSize {
                width: 320.0,
                height: 320.0,
                recommended: (2, 4)
            }]
        );
        assert_eq!(
            france.rules,
            [RandomMapRule {
                id: Id::from("difficultylevel"),
                default: Some("MEDIUM".into()),
                shown: false
            }]
        );
        let brushes: Vec<_> = (france.brushes.iter())
            .map(|b| {
                (
                    b.kind,
                    b.terrain.as_str(),
                    b.range,
                    b.shown,
                    b.override_same,
                )
            })
            .collect();
        assert_eq!(
            brushes,
            [
                (BrushKind::Blob, "temperate_grass", [0.0, 20.0], true, true),
                (
                    BrushKind::Streak,
                    "temperate_mountain",
                    [1.0, 5.0],
                    false,
                    false
                ),
                (BrushKind::Blob, "temperate_grass", [0.0, 20.0], true, true),
            ]
        );
        let [side] = &france.kingdoms[..] else {
            panic!("{:?}", france.kingdoms);
        };
        assert_eq!(side.name, "Side 1");
        assert!(side.playable && !side.independent);
        assert_eq!(side.colour, Some(Id::from("blue")));
        assert_eq!(side.team, None);
        assert!(!france.heroes.shown);
    }
}
