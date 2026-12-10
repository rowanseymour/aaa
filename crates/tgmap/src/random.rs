//! Maps made by the random map generator from one of the game's random
//! map setups, rather than read from a file.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use tgck::map::{Actor, Detail, State, Sun, Thing, Updatable};
use tgdata::{GameData, Id, Nation, RandomMapKingdom, RandomMapSetup, RuleValues};

use crate::generator::{self, Choices, Generated, Inputs, Settings, Side};
use crate::units::{Outcome, Player, Team};
use crate::{Brief, Ground, Map, Parts, Recruits, Relation, StoredRules};

/// What a random map is generated from, which every machine generating it
/// must have the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RandomMap {
    /// The setup's id, such as `rmc_france`.
    pub setup: Id,
    /// In metres, one of the setup's sizes.
    pub size: [f32; 2],
    /// Each terrain brush's value, in the setup's order.
    pub terrain: Vec<f32>,
    /// Each group's value, by the group as the setup writes it.
    pub groups: BTreeMap<Id, f32>,
}

/// Where the Random Map dialog's choices stand for a setup, before
/// confirming it settles them into a [`RandomMap`].
#[derive(Debug, Clone, PartialEq)]
pub struct Sliders {
    /// In metres, one of the setup's sizes.
    pub size: [f32; 2],
    /// Each terrain entry's value, in the setup's order.
    pub terrain: Vec<f32>,
    /// Each group's value, unscaled, by the group as the setup writes it.
    pub groups: BTreeMap<Id, f32>,
}

impl Sliders {
    /// What the dialog first offers for `setup`: its first size and every
    /// value in the middle of its range.
    pub fn middle(setup: &RandomMapSetup) -> Sliders {
        let middle = |[low, high]: [f32; 2]| low + (high - low) / 2.0;
        let mut groups = BTreeMap::new();
        for g in &setup.groups {
            groups
                .entry(g.setting.clone())
                .or_insert_with(|| middle(g.range));
        }
        Sliders {
            size: (setup.sizes.first()).map_or([0.0; 2], |s| [s.width, s.height]),
            terrain: setup.brushes.iter().map(|b| middle(b.range)).collect(),
            groups,
        }
    }

    /// Whether these are for `setup` as it is: a value for each of its
    /// terrain entries and groups, and one of its sizes.
    pub fn fit(&self, setup: &RandomMapSetup) -> bool {
        let groups: std::collections::BTreeSet<&Id> =
            setup.groups.iter().map(|g| &g.setting).collect();
        let values = self.terrain.iter().chain(self.groups.values());
        self.terrain.len() == setup.brushes.len()
            && self.groups.keys().eq(groups)
            && values.chain(&self.size).all(|v| v.is_finite())
            && (setup.sizes.iter()).any(|s| [s.width, s.height] == self.size)
    }
}

/// How finely a slider spanning `span` moves: tenths across 1 or less,
/// else whole numbers, shrunk where `whole` so a whole number of steps
/// fills the span.
pub fn slider_step(span: f32, whole: bool) -> f32 {
    let step = if span <= 1.0 { 0.1 } else { 1.0 };
    match whole && span > 0.0 {
        true => span / (span / step).ceil(),
        false => step,
    }
}

/// How many times its value a group of `setup` aims to place at
/// `width` metres across.
pub fn group_scale(setup: &RandomMapSetup, area_factor: f32, width: f32) -> f32 {
    match area_factor {
        0.0 => 1.0,
        f => libm::powf(width / setup.reference_size, f),
    }
}

impl RandomMap {
    /// The settings the Random Map dialog first offers for `setup`,
    /// settled as confirming it settles them.
    pub fn first(setup: &RandomMapSetup, fraction: impl FnMut() -> f32) -> RandomMap {
        RandomMap::settle(setup, &Sliders::middle(setup), fraction)
    }

    /// The settings the dialog's `sliders` come to as it's confirmed:
    /// `fraction` draws the values of those it doesn't offer, or offers
    /// locked, from the confirming machine's own numbers.
    pub fn settle(
        setup: &RandomMapSetup,
        sliders: &Sliders,
        mut fraction: impl FnMut() -> f32,
    ) -> RandomMap {
        let mut value = |[low, high]: [f32; 2], slid: Option<f32>, offered: bool| match offered {
            true => slid.unwrap_or(low + (high - low) / 2.0).clamp(low, high),
            false => low + (high - low) * fraction(),
        };
        let mut terrain: Vec<f32> = (setup.brushes.iter().enumerate())
            .map(|(i, b)| {
                value(
                    b.range,
                    sliders.terrain.get(i).copied(),
                    b.shown && !b.locked,
                )
            })
            .collect();
        for (i, overriding) in setup.brushes.iter().enumerate() {
            if !overriding.override_same {
                continue;
            }
            let [low, high] = overriding.range;
            let along = match high > low {
                true => (terrain[i] - low) / (high - low),
                false => 0.0,
            };
            for (j, b) in setup.brushes.iter().enumerate() {
                if b.terrain == overriding.terrain {
                    terrain[j] = b.range[0] + (b.range[1] - b.range[0]) * along;
                }
            }
        }
        let mut groups = BTreeMap::new();
        for g in &setup.groups {
            if !groups.contains_key(&g.setting) {
                let slid = sliders.groups.get(&g.setting).copied();
                let v = value(g.range, slid, g.shown && !g.locked) + GROUP_NUDGE;
                groups.insert(g.setting.clone(), v);
            }
        }
        RandomMap {
            setup: setup.id.clone(),
            size: sliders.size,
            terrain,
            groups,
        }
    }

    /// The settled values as the dialog offers them again.
    pub fn sliders(&self) -> Sliders {
        Sliders {
            size: self.size,
            terrain: self.terrain.clone(),
            groups: (self.groups.iter())
                .map(|(g, &v)| (g.clone(), v - GROUP_NUDGE))
                .collect(),
        }
    }
}

/// Added to a group's settled value so a slider showing a whole number
/// gives that count.
const GROUP_NUDGE: f32 = 0.0001;

/// What the match has settled for a random map's sides, by player id, as
/// [`Brief::random`] numbers them.
#[derive(Debug, Clone, Default)]
pub struct Chosen {
    pub nations: BTreeMap<u32, Id>,
    pub factions: BTreeMap<u32, Id>,
    /// The teams sides are put in, each a list of player ids.
    pub teams: Option<Vec<Vec<u32>>>,
    /// The sides that leave the match before the map is made.
    pub leaving: HashSet<u32>,
    pub difficulty: Option<Id>,
}

/// A setup's sides are numbered from 1 in its order, its teams after them.
fn player_id(index: usize) -> u32 {
    index as u32 + 1
}

impl Brief {
    /// What the lobby shows of a random map of `setup`, before its sides'
    /// open choices are drawn.
    pub fn random(game: &GameData, setup: &Id) -> Result<Brief, String> {
        let setups = game.random_map_setups();
        let setup = find(&setups, setup)?;
        // What the setup fixes shows; the rest is open.
        let choices: Vec<Choices> = (setup.kingdoms.iter())
            .map(|k| Choices {
                colour: k.colour.clone(),
                nation: k.nation.clone(),
                general: k.faction.clone(),
            })
            .collect();
        let (players, teams) = sides(game, setup, &choices, &Chosen::default());
        Ok(Brief {
            name: setup.name.clone(),
            description: setup.description.clone(),
            size: setup.sizes.first().map(|s| [s.width, s.height]),
            players,
            teams,
            rules: stored_rules(setup),
            local: None,
            named: Vec::new(),
        })
    }
}

impl Map {
    /// Generates the map `random` describes from `seed`, with its sides as
    /// `chosen` settles them, each playing as the nation it's given or
    /// drawn.
    pub fn random(
        game: &GameData,
        recruits: &Recruits,
        random: &RandomMap,
        seed: u32,
        chosen: &Chosen,
    ) -> Result<Map, String> {
        let setups = game.random_map_setups();
        let setup = find(&setups, &random.setup)?;
        let inputs = Inputs::new(game, &setups);
        let choices: Vec<Choices> = (setup.kingdoms.iter().enumerate())
            .map(|(i, k)| {
                let p = player_id(i);
                Choices {
                    colour: k.colour.clone(),
                    nation: k.nation.clone().or_else(|| chosen.nations.get(&p).cloned()),
                    general: k
                        .faction
                        .clone()
                        .or_else(|| chosen.factions.get(&p).cloned()),
                }
            })
            .collect();
        // A setup's teams are filled in its order; a side alone, as in a
        // free-for-all, is on none.
        let team_of = |p: u32, k: &RandomMapKingdom| match &chosen.teams {
            Some(teams) => (teams.iter().position(|t| t.contains(&p) && t.len() > 1))
                .and_then(|t| setup.teams.get(t))
                .map(|(id, _)| id.clone()),
            None => k.team.clone(),
        };
        let taking_part: Vec<Side> = (setup.kingdoms.iter().enumerate())
            .filter(|&(i, _)| !chosen.leaving.contains(&player_id(i)))
            .map(|(i, k)| Side {
                id: k.id.clone(),
                team: team_of(player_id(i), k),
            })
            .collect();
        let values: HashMap<Id, f32> = (random.groups.iter())
            .map(|(id, v)| (id.clone(), *v))
            .collect();
        let settings = Settings {
            setup,
            sides: &taking_part,
            values: &values,
            difficulty: chosen.difficulty.as_ref(),
            choices: &choices,
        };
        let generated =
            generator::generate(random.size, &random.terrain, &settings, seed, &inputs)?;
        let (players, teams) = sides(game, setup, &generated.choices, chosen);
        let all = game.nations();
        let nations: HashMap<u32, Nation> = (players.iter())
            .filter_map(|p| {
                let id = p.nation.as_deref()?;
                Some((p.id, all.iter().find(|n| n.id.as_str() == id)?.clone()))
            })
            .collect();
        let numbers = generated.numbers;
        let parts = parts(game, recruits, setup, generated, players, teams, &inputs)?;
        let sun = parts.1;
        let starting = crate::Starting {
            nations: &nations,
            numbers,
        };
        let mut map = Map::assemble(game, recruits, parts.0, Some(starting))?;
        if let Some(sun) = sun {
            map.light(&sun);
            map.sun.dimmer = 1.0;
            map.sun.target_dimmer = 1.0;
        }
        Ok(map)
    }
}

/// The setup `id` among `setups`.
fn find<'s>(setups: &'s [RandomMapSetup], id: &Id) -> Result<&'s RandomMapSetup, String> {
    (setups.iter())
        .find(|s| s.id == *id)
        .ok_or_else(|| format!("no random map setup {id}"))
}

/// The world rules a setup sets, those it doesn't offer fixed.
fn stored_rules(setup: &RandomMapSetup) -> StoredRules {
    let mut out = StoredRules::default();
    let values: &mut RuleValues = &mut out.values;
    for rule in &setup.rules {
        if let Some(value) = &rule.default {
            values.insert(rule.id.clone(), value.clone());
        }
        if !rule.shown {
            out.fixed.push(rule.id.clone());
        }
    }
    out
}

/// The players and teams of a setup's sides, with the colours, nations and
/// generals in `choices`, each side's in the setup's order, in the teams
/// `chosen` puts them in or else the setup's, standing toward each other
/// as the setup's relations say.
fn sides(
    game: &GameData,
    setup: &RandomMapSetup,
    choices: &[Choices],
    chosen: &Chosen,
) -> (Vec<Player>, Vec<Team>) {
    let colours = game.kingdom_colors();
    let rules = game.economy_rules();
    let stockpile = rules.stockpile_default.clamp(0.0, rules.stockpile_max);
    let kingdoms = &setup.kingdoms;
    let names: Vec<String> = match &chosen.teams {
        Some(teams) => (0..teams.len()).map(|t| format!("team_{t}")).collect(),
        None => setup.teams.iter().map(|(_, name)| name.clone()).collect(),
    };
    let team_of = |i: usize, k: &RandomMapKingdom| match &chosen.teams {
        Some(teams) => teams.iter().position(|t| t.contains(&player_id(i))),
        None => (k.team.as_ref()).and_then(|t| setup.teams.iter().position(|(id, _)| id == t)),
    };
    let mut teams: Vec<Team> = (names.into_iter().enumerate())
        .map(|(t, name)| Team {
            id: player_id(kingdoms.len() + t),
            name,
            relations: vec![Relation::Enemy; kingdoms.len()],
            team_relations: Vec::new(),
        })
        .collect();
    let count = teams.len();
    for (t, team) in teams.iter_mut().enumerate() {
        team.team_relations = (0..count)
            .map(|u| match u == t {
                true => Relation::Ally,
                false => Relation::Enemy,
            })
            .collect();
    }
    let mut players: Vec<Player> = (kingdoms.iter().zip(choices).enumerate())
        .map(|(i, (k, choice))| {
            let color = choice.colour.as_ref().map_or("", Id::as_str);
            Player {
                id: player_id(i),
                name: k.name.clone(),
                color: color.to_string(),
                rgb: colours.get(&Id::from(color)).copied().unwrap_or([1.0; 3]),
                team: team_of(i, k),
                independent: k.independent,
                playable: k.playable,
                required: k.required,
                ai_profile: None,
                default_defeat: true,
                outcome: Outcome::Playing,
                won_by_cities: false,
                resigned: false,
                nation: choice.nation.as_ref().map(Id::to_string),
                faction: choice.general.as_ref().map(Id::to_string),
                relations: (0..kingdoms.len())
                    .map(|j| match i == j {
                        true => Relation::Itself,
                        false => Relation::Enemy,
                    })
                    .collect(),
                team_relations: vec![Relation::Enemy; count],
                stockpile,
                default_stockpile: true,
                stockpile_bonus: 0.0,
                technologies: Vec::new(),
                handicap: None,
                barred: Vec::new(),
            }
        })
        .collect();
    for (a, k) in kingdoms.iter().enumerate() {
        if chosen.leaving.contains(&player_id(a)) {
            continue;
        }
        for (pattern, relation) in &k.relations {
            let relation = match relation.as_str().to_ascii_uppercase().as_str() {
                "ALLY" => Relation::Ally,
                "NEUTRAL" => Relation::Neutral,
                _ => Relation::Enemy,
            };
            for b in named(kingdoms, a, pattern) {
                if !chosen.leaving.contains(&player_id(b)) {
                    set_both_ways(&mut players, &mut teams, [a, b], relation);
                }
            }
        }
    }
    (players, teams)
}

/// The sides of `kingdoms` other than the `a`th that a relation's
/// `pattern` names: those whose id starts with what comes before a `*`,
/// else the one whose id it is.
fn named(kingdoms: &[RandomMapKingdom], a: usize, pattern: &str) -> Vec<usize> {
    let names = |id: &str| match pattern.split_once('*') {
        Some((prefix, _)) => id.starts_with(prefix),
        None => id == pattern,
    };
    (kingdoms.iter().enumerate())
        .filter(|&(b, k)| b != a && names(k.id.as_str()))
        .map(|(b, _)| b)
        .collect()
}

/// Sets how sides `a` and `b` stand toward each other, each standing in
/// for its team if it has one; nothing where both have.
fn set_both_ways(players: &mut [Player], teams: &mut [Team], [a, b]: [usize; 2], r: Relation) {
    match (players[a].team, players[b].team) {
        (Some(_), Some(_)) => {}
        (Some(t), None) => {
            players[b].team_relations[t] = r;
            teams[t].relations[b] = r;
        }
        (None, Some(t)) => {
            players[a].team_relations[t] = r;
            teams[t].relations[a] = r;
        }
        (None, None) => {
            players[a].relations[b] = r;
            players[b].relations[a] = r;
        }
    }
}

/// What a generated map is made of, with the sun preset it picked.
fn parts(
    game: &GameData,
    recruits: &Recruits,
    setup: &RandomMapSetup,
    generated: Generated,
    players: Vec<Player>,
    teams: Vec<Team>,
    inputs: &Inputs,
) -> Result<(Parts, Option<tgdata::defs::Sun>), String> {
    let Generated {
        shaped, placement, ..
    } = generated;
    let land = &shaped.land;
    if land.rows != land.cols {
        return Err(format!("{}: maps must be square", setup.id));
    }
    let [heights, mountain] = generator::height_maps(land, &inputs.rules);
    let mut terrain = generator::terrain(land);
    terrain.biome = setup.biome.as_ref().map_or_else(String::new, Id::to_string);
    let ground = Ground::new(&heights, &mountain, &terrain, &game.terrain_variations())?;
    let owner = |side: &Id| {
        (setup.kingdoms.iter())
            .position(|k| k.id == *side)
            .map_or(0, player_id)
    };
    let mut next = player_id(setup.kingdoms.len() + setup.teams.len());
    let mut id = || {
        next += 1;
        next - 1
    };
    let bodies = &recruits.bodies;
    let mut things = Vec::new();
    for (side, at) in &placement.starts {
        things.push(actor(
            id(),
            "start_loc",
            owner(side),
            *at,
            [0.0, -1.0],
            &ground,
            false,
        ));
    }
    let mut warnings = Vec::new();
    let mut given = HashMap::new();
    for o in &placement.objects {
        let body = bodies.get(&o.template);
        let water_based = body.is_some_and(|b| b.water_based);
        let kingdom = match body.is_some_and(|b| b.ownable) {
            true => o.side.as_ref().map_or(0, owner),
            false => 0,
        };
        let placing = inputs.placing(&o.template);
        let (at, facing) = (o.position, o.facing);
        let template = o.template.as_str();
        let mut thing = created(
            id(),
            template,
            placing,
            kingdom,
            at,
            facing,
            &ground,
            water_based,
        );
        thing.placement.variation = o.aspect.map_or(-1, |a| a as i32);
        thing.placement.scale = o.scale;
        if !o.properties.is_empty() {
            given.insert(thing.head.id, o.properties.clone());
        }
        things.push(thing);
    }
    let sun = (shaped.sun.as_ref()).and_then(|id| {
        let presets = game.sun_presets();
        let found = presets.into_iter().find(|s| {
            s.ids
                .as_ref()
                .is_some_and(|p| p.as_str().eq_ignore_ascii_case(id.as_str()))
        });
        if found.is_none() {
            warnings.push(format!("no sun {id}"));
        }
        found
    });
    let new = game.new_map_sun();
    let parts = Parts {
        title: setup.name.clone(),
        heights,
        mountain,
        terrain,
        things,
        defenders: None,
        world_version: tgck::map::World::MAX_VERSION,
        sun: Sun {
            version: 2,
            updatable: Updatable { version: 1, id: 0 },
            direction: new.direction,
            diffuse: new.diffuse,
            ambient: new.ambient,
            specular: new.specular,
            target_diffuse: new.diffuse,
            target_ambient: new.ambient,
            target_specular: new.specular,
            color_fade_time: 0.0,
            dimmer: new.dimmer,
            target_dimmer: new.dimmer,
            dimmer_fade_time: 0.0,
            last_update_time: 0.0,
            overlays: None,
        },
        weather: shaped.weather.clone(),
        players,
        teams,
        rules: stored_rules(setup),
        triggers: None,
        strings: tgdata::Strings::default(),
        objectives: Vec::new(),
        given,
        warnings,
        saved: false,
    };
    Ok((parts, sun))
}

/// A thing of `template` as it's created on a map: an actor owned by
/// `kingdom`, 0 for nobody, where `placing` makes it one, else scenery.
#[allow(clippy::too_many_arguments)]
pub(crate) fn created(
    id: u32,
    template: &str,
    placing: Option<&tgdata::Placing>,
    kingdom: u32,
    at: [f32; 2],
    facing: [f32; 2],
    ground: &Ground,
    water_based: bool,
) -> Thing {
    match placing.map(|p| (p.actor, p.reactive)) {
        Some((true, _)) => actor(id, template, kingdom, at, facing, ground, water_based),
        Some((false, true)) => {
            let mut thing = scenery(id, template, at, facing, ground, water_based);
            thing.head.class = tgck::map::REACTIVE_SCENERY;
            thing.detail = Detail::ReactiveScenery(tgck::map::ReactiveScenery {
                template_parts: 0,
                stir: None,
                topple: None,
            });
            thing
        }
        _ => scenery(id, template, at, facing, ground, water_based),
    }
}

/// Where a thing stands at `at`: on the ground, or on the water for one
/// that floats.
fn standing_at(ground: &Ground, at: [f32; 2], water_based: bool) -> [f32; 3] {
    let z = match water_based {
        true => ground.float_at(at),
        false => ground.height_at(at),
    };
    [at[0], at[1], z]
}

/// An actor of `template` owned by `kingdom`, 0 for nobody.
fn actor(
    id: u32,
    template: &str,
    kingdom: u32,
    at: [f32; 2],
    facing: [f32; 2],
    ground: &Ground,
    water_based: bool,
) -> Thing {
    let trailer = tgck::map::Trailer {
        main_component: -1,
        required_object: None,
        old_stance: None,
        saved_group: None,
        group: None,
        map_string: None,
        map_text: None,
        towing: None,
        number: None,
        lists: None,
        num_deploying: None,
    };
    let mut thing = scenery(id, template, at, facing, ground, water_based);
    thing.head.class = tgck::map::ACTOR;
    thing.detail = Detail::Actor(Actor {
        version: 14,
        kingdom,
        states: 0,
        template_components: 0,
        components: 0,
        state: State::Decoded {
            components: Vec::new(),
            trailer: Box::new(trailer),
        },
    });
    thing
}

/// Scenery of `template`, which nobody owns.
fn scenery(
    id: u32,
    template: &str,
    at: [f32; 2],
    facing: [f32; 2],
    ground: &Ground,
    water_based: bool,
) -> Thing {
    Thing {
        head: tgck::map::Head {
            template: template.to_string(),
            class: tgck::map::SCENERY,
            id,
            name: String::new(),
            created: 0.0,
            position: standing_at(ground, at, water_based),
            facing: [facing[0], facing[1], 0.0],
            flags: 0,
        },
        placement: tgck::map::Placement {
            scale: 1.0,
            variation: -1,
            seen_by: 0,
            remembered: Vec::new(),
        },
        detail: Detail::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgdata::{ObjectGroup, TerrainBrush};

    fn kingdom(id: &str, relations: &[(&str, &str)]) -> RandomMapKingdom {
        RandomMapKingdom {
            id: Id::from(id),
            name: id.to_string(),
            independent: false,
            playable: true,
            required: false,
            starting_pos: [0.0; 2],
            team: None,
            nation: None,
            faction: None,
            colour: None,
            relations: (relations.iter())
                .map(|(k, r)| (k.to_string(), Id::from(*r)))
                .collect(),
        }
    }

    fn brush(terrain: &str, range: [f32; 2], shown: bool, override_same: bool) -> TerrainBrush {
        TerrainBrush {
            kind: tgdata::BrushKind::Blob,
            terrain: Id::from(terrain),
            range,
            shown,
            locked: false,
            override_same,
            first_variation_only: false,
            attach: Vec::new(),
            attach_range: 0.0,
            blob: tgdata::BlobShape {
                size: [0.0; 2],
                consistency: 0.0,
                proximity: 0.0,
                fuzzy: 0.0,
                bias: None,
                bias_factor: 0.0,
                micro: None,
            },
            streak: tgdata::StreakShape {
                count: [0; 2],
                length: [0.0; 2],
                width: [0.0; 2],
                angle: [0.0; 2],
            },
        }
    }

    fn group(setting: &str, range: [f32; 2], shown: bool) -> ObjectGroup {
        ObjectGroup {
            id: Id::from(setting),
            setting: Id::from(setting),
            name: setting.into(),
            actor: false,
            range,
            area_factor: 1.0,
            shown,
            locked: false,
            least: 0.0,
            required: Vec::new(),
            objects: Vec::new(),
            balanced: false,
            search: None,
            spacing: [0.0; 2],
            start_weight: 0.0,
            restrictions: Vec::new(),
            side: None,
            difficulty: None,
            properties: Vec::new(),
        }
    }

    fn setup() -> RandomMapSetup {
        let size = |w: f32| tgdata::RandomMapSize {
            width: w,
            height: w,
            recommended: (2, 4),
        };
        RandomMapSetup {
            id: Id::from("rmc_test"),
            name: "Test".into(),
            description: String::new(),
            listed: true,
            biome: None,
            reference_size: 320.0,
            sizes: vec![size(320.0), size(448.0)],
            suns: Vec::new(),
            weathers: Vec::new(),
            max_water: None,
            max_mountain: None,
            balanced: true,
            team_distance: 96.0,
            noise: Vec::new(),
            rules: Vec::new(),
            brushes: vec![
                brush("grass", [0.0, 20.0], true, true),
                brush("dirt", [2.0, 4.0], true, false),
                brush("grass", [10.0, 12.0], false, false),
                brush("water", [1.0, 3.0], false, false),
            ],
            kingdoms: Vec::new(),
            groups: vec![
                group("trees", [0.0, 10.0], true),
                group("rocks", [4.0, 8.0], false),
            ],
            teams: Vec::new(),
            heroes: tgdata::RandomMapHeroes {
                min: 0,
                max: 0,
                shown: false,
            },
        }
    }

    #[test]
    fn the_dialog_first_offers_the_first_size_and_every_value_in_the_middle() {
        let setup = setup();
        let sliders = Sliders::middle(&setup);
        assert_eq!(sliders.size, [320.0, 320.0]);
        assert_eq!(sliders.terrain, [10.0, 3.0, 11.0, 2.0]);
        assert_eq!(
            sliders.groups,
            BTreeMap::from([(Id::from("rocks"), 6.0), (Id::from("trees"), 5.0)])
        );
        assert!(sliders.fit(&setup));
    }

    #[test]
    fn settling_takes_shown_sliders_draws_the_rest_and_follows_overrides() {
        let setup = setup();
        let mut sliders = Sliders::middle(&setup);
        sliders.size = [448.0, 448.0];
        sliders.terrain = vec![5.0, 4.0, 99.0, 99.0];
        sliders.groups.insert(Id::from("trees"), 7.0);
        sliders.groups.insert(Id::from("rocks"), 99.0);
        let random = RandomMap::settle(&setup, &sliders, || 0.5);
        assert_eq!(random.setup, Id::from("rmc_test"));
        assert_eq!(random.size, [448.0, 448.0]);
        // Grass overrides grass: a quarter along its range puts the
        // hidden grass a quarter along its own. Water is drawn.
        assert_eq!(random.terrain, [5.0, 4.0, 10.5, 2.0]);
        // A hidden group is drawn whatever its slider says.
        assert_eq!(random.groups[&Id::from("trees")], 7.0001);
        assert_eq!(random.groups[&Id::from("rocks")], 6.0001);
    }

    #[test]
    fn settled_values_offered_again_settle_the_same() {
        let setup = setup();
        let mut sliders = Sliders::middle(&setup);
        sliders.terrain[0] = 5.0;
        sliders.groups.insert(Id::from("trees"), 7.0);
        let random = RandomMap::settle(&setup, &sliders, || 0.25);
        let offered = random.sliders();
        assert!(offered.fit(&setup));
        assert_eq!(offered.groups[&Id::from("trees")], 7.0);
        assert_eq!(RandomMap::settle(&setup, &offered, || 0.25), random);
    }

    #[test]
    fn sliders_for_a_setup_since_changed_no_longer_fit() {
        let setup = setup();
        let sliders = Sliders::middle(&setup);
        let mut fewer = setup.clone();
        fewer.brushes.pop();
        assert!(!sliders.fit(&fewer));
        let mut regrouped = setup.clone();
        regrouped.groups.pop();
        assert!(!sliders.fit(&regrouped));
        let mut resized = setup.clone();
        resized.sizes.remove(0);
        assert!(!sliders.fit(&resized));
        let mut broken = sliders.clone();
        broken.terrain[0] = f32::NAN;
        assert!(!broken.fit(&setup));
    }

    #[test]
    fn a_slider_steps_in_tenths_or_wholes_shrunk_to_fill_its_span() {
        assert_eq!(slider_step(1.0, false), 0.1);
        assert_eq!(slider_step(20.0, false), 1.0);
        assert_eq!(slider_step(2.5, true), 2.5 / 3.0);
        assert_eq!(group_scale(&setup(), 1.0, 640.0), 2.0);
        assert_eq!(group_scale(&setup(), 0.0, 640.0), 1.0);
    }

    #[test]
    fn relations_name_sides_by_prefix_and_later_ones_win_both_ways() {
        let kingdoms = [
            kingdom("side01", &[]),
            kingdom("side02", &[]),
            kingdom("side_herd", &[("side*", "NEUTRAL")]),
            kingdom("side_enemy", &[("side*", "ENEMY")]),
            kingdom("Side9", &[]),
        ];
        assert_eq!(named(&kingdoms, 2, "side*"), [0, 1, 3]);
        assert_eq!(named(&kingdoms, 0, "side_herd"), [2]);
        let mut players: Vec<Player> = (0..5)
            .map(|i| Player {
                id: player_id(i),
                name: String::new(),
                color: String::new(),
                rgb: [1.0; 3],
                team: None,
                independent: false,
                playable: true,
                required: false,
                ai_profile: None,
                default_defeat: true,
                outcome: Outcome::Playing,
                won_by_cities: false,
                resigned: false,
                nation: None,
                faction: None,
                relations: vec![Relation::Enemy; 5],
                team_relations: vec![Relation::Enemy; 1],
                stockpile: 0.0,
                default_stockpile: true,
                stockpile_bonus: 0.0,
                technologies: Vec::new(),
                handicap: None,
                barred: Vec::new(),
            })
            .collect();
        players[1].team = Some(0);
        let mut teams = vec![Team {
            id: 9,
            name: String::new(),
            relations: vec![Relation::Enemy; 5],
            team_relations: vec![Relation::Ally],
        }];
        for b in named(&kingdoms, 2, "side*") {
            set_both_ways(&mut players, &mut teams, [2, b], Relation::Neutral);
        }
        for b in named(&kingdoms, 3, "side*") {
            set_both_ways(&mut players, &mut teams, [3, b], Relation::Enemy);
        }
        assert_eq!(players[0].relations[2], Relation::Neutral);
        assert_eq!(players[2].relations[0], Relation::Neutral);
        // The teamed side's team stands for it.
        assert_eq!(teams[0].relations[2], Relation::Neutral);
        assert_eq!(players[2].team_relations[0], Relation::Neutral);
        // The enemy's entry overwrites the herds' toward it, both ways.
        assert_eq!(players[2].relations[3], Relation::Enemy);
        assert_eq!(players[3].relations[2], Relation::Enemy);
    }
}
