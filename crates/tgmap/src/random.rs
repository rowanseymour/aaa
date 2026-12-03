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

impl RandomMap {
    /// The settings the Random Map dialog first offers for `setup`, at
    /// its first size and every slider in the middle, settled as
    /// confirming it settles them: `fraction` draws the values of those
    /// it doesn't offer, from the confirming machine's own numbers.
    pub fn first(setup: &RandomMapSetup, mut fraction: impl FnMut() -> f32) -> RandomMap {
        let mut value = |range: [f32; 2], offered: bool| match offered {
            true => (range[0] + range[1]) / 2.0,
            false => range[0] + (range[1] - range[0]) * fraction(),
        };
        let mut terrain: Vec<f32> = (setup.brushes.iter())
            .map(|b| value(b.range, b.shown && !b.locked))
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
                // So a slider showing a whole number gives that count.
                let v = value(g.range, g.shown && !g.locked) + 0.0001;
                groups.insert(g.setting.clone(), v);
            }
        }
        RandomMap {
            setup: setup.id.clone(),
            size: (setup.sizes.first()).map_or([0.0; 2], |s| [s.width, s.height]),
            terrain,
            groups,
        }
    }
}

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
        let choices = vec![Choices::default(); setup.kingdoms.len()];
        let (players, teams) = sides(game, setup, &choices, &Chosen::default());
        Ok(Brief {
            name: setup.name.clone(),
            description: setup.description.clone(),
            size: setup.sizes.first().map(|s| [s.width, s.height]),
            players,
            teams,
            rules: stored_rules(setup),
            local: None,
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
        let team_of = |p: u32, k: &RandomMapKingdom| match &chosen.teams {
            Some(teams) => (teams.iter().position(|t| t.contains(&p)))
                .map(|t| Id::from(format!("chosen{t}").as_str())),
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
    let mut warned = HashSet::new();
    for o in &placement.objects {
        let body = bodies.get(&o.template);
        let water_based = body.is_some_and(|b| b.water_based);
        let kingdom = match body.is_some_and(|b| b.ownable) {
            true => o.side.as_ref().map_or(0, owner),
            false => 0,
        };
        // Play has no way to give them.
        if !o.properties.is_empty() && warned.insert(o.group.clone()) {
            let group = o.group.as_ref().map_or("", Id::as_str);
            warnings.push(format!("{group}: its objects' properties aren't given"));
        }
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
        players,
        teams,
        rules: stored_rules(setup),
        triggers: None,
        strings: tgdata::Strings::default(),
        objectives: Vec::new(),
        warnings,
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
            trailer,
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
            position: standing_at(ground, at, water_based),
            facing: [facing[0], facing[1], 0.0],
            flags: 0,
        },
        placement: tgck::map::Placement {
            scale: 1.0,
            variation: -1,
            seen_by: 0,
        },
        detail: Detail::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
