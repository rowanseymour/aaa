//! Where a computer player has what it recruits delivered: dropped from
//! the air near a fight it wants to win, or landed from a boat.

use tgdata::Id;
use tgdata::sai::Recruiting;
use tgmap::{Domain, RegionKind};

use super::economy::find_spot;
use super::picture::{Picture, combat_value};
use super::planner::{Goal, Key, Planner, Work};
use crate::Piece;

/// What landing somewhere it can't get to from the recruiter costs.
const UNREACHABLE: f32 = 10000.0;

/// How what's recruited gets to where it's going.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Carried {
    /// It comes out of the building.
    Out,
    Air,
    Boat,
}

impl Carried {
    /// How `template`, recruited at a building of no settlement, is
    /// carried.
    pub fn of(rules: &crate::Rules, template: &Id) -> Carried {
        if rules.airlifts.contains_key(template) {
            Carried::Air
        } else if rules.transports.contains_key(template) {
            Carried::Boat
        } else {
            Carried::Out
        }
    }
}

/// A fight as the last planning think weighed it.
#[derive(Debug, Clone, Copy)]
struct Fight {
    region: usize,
    attack: bool,
    priority: f32,
    /// The strength it wanted.
    wanted: f32,
}

/// The attack and defend goals of its last planning think, which say
/// where what it recruits by air is wanted, since recruit goals are made
/// before this think's.
#[derive(Debug, Default)]
pub(super) struct Memory {
    fights: Vec<Fight>,
}

impl Memory {
    /// Keeps the region fights among `goals`, weighed.
    pub fn remember(&mut self, goals: &[Goal]) {
        self.fights = (goals.iter())
            .filter(|g| matches!(g.key, Key::Attack(_) | Key::Defend(_)))
            .filter_map(|g| match g.work {
                Work::Force {
                    region,
                    attack,
                    strength,
                    ..
                } => Some(Fight {
                    region,
                    attack,
                    priority: g.priority,
                    wanted: strength.target,
                }),
                _ => None,
            })
            .collect();
    }

    fn priority(&self, region: usize, attack: bool) -> f32 {
        (self.fights.iter())
            .find(|f| f.region == region && f.attack == attack)
            .map_or(0.0, |f| f.priority)
    }
}

/// Its side's influence over the enemy's in `region`: `none` where it
/// has none, `max` where only it has any.
fn influence(picture: &Picture, region: usize, none: f32, max: f32) -> f32 {
    let ours = picture.friendly[region] + picture.friendly_static[region];
    let theirs = picture.enemy[region] + picture.enemy_static[region];
    match (ours > 0.0, theirs > 0.0) {
        (false, _) => none,
        (true, false) => max,
        (true, true) => ours / theirs,
    }
}

/// Where a recruit of `template` that `recruiter` sends by air is
/// dropped; none when there's nowhere it's wanted.
pub(super) fn drop_at(
    planner: &mut Planner,
    picture: &Picture,
    template: &Id,
    recruiter: [f32; 2],
) -> Option<[f32; 2]> {
    let r = planner.ego().goal_engine.recruiting.clone();
    let Some(to) = reinforce(planner, picture, &r) else {
        let main = picture.world.regions.main_island();
        if picture.region(recruiter).is_some_and(|h| main.contains(&h)) {
            return None;
        }
        return Some(picture.centre(landing(picture, recruiter, &r)?));
    };
    let region = drop_region(planner, picture, to, &r);
    Some(spot(planner, picture, template, region))
}

/// The region a drop goes to reinforce: a fight its units are in, or an
/// attack it's carrying out on the main island, the more evenly matched
/// the better.
fn reinforce(planner: &mut Planner, picture: &Picture, r: &Recruiting) -> Option<usize> {
    let world = picture.world;
    let memory = &planner.delivering;
    let mut candidates: Vec<(usize, f32, f32)> = Vec::new();
    let mut fought: Vec<usize> = (picture.organizations.iter())
        .filter(|&&o| !world.organizations[o].engaged.is_empty())
        .filter_map(|&o| picture.region_of(o))
        .collect();
    fought.sort_unstable();
    fought.dedup();
    for region in fought {
        let p = (memory.priority(region, true)).max(memory.priority(region, false));
        if p > 0.0 {
            let (min, max) = (r.recruit_by_air_min_ratio, r.recruit_by_air_max_ratio);
            candidates.push((region, p, influence(picture, region, min, max)));
        }
    }
    let main = world.regions.main_island();
    let combat = &planner.ego().goal_engine.combat;
    for fight in memory.fights.iter().filter(|f| f.attack) {
        let key = Key::Attack(fight.region);
        if !main.contains(&fight.region) || !planner.carried_out(&key) {
            continue;
        }
        let brought = brought(planner, picture, fight.region, combat);
        let ratio = match (brought > 0.0, fight.wanted > 0.0) {
            (false, _) => r.recruit_by_air_min_ratio,
            (true, false) => r.recruit_by_air_max_ratio,
            (true, true) => brought / fight.wanted,
        };
        candidates.push((fight.region, fight.priority, ratio));
    }
    let mut best: Option<(f32, usize)> = None;
    for (region, priority, ratio) in candidates {
        let score = priority * need(r, ratio) + planner.fuzz(r.recruit_by_air_fuzziness);
        if score > 0.0 && best.is_none_or(|(b, _)| score > b) {
            best = Some((score, region));
        }
    }
    best.map(|(_, region)| region)
}

/// The strength its units brought last think to the attack on `region`
/// and the attacks linked to it, builders at their share.
fn brought(
    planner: &Planner,
    picture: &Picture,
    region: usize,
    combat: &tgdata::sai::Combat,
) -> f32 {
    let world = picture.world;
    let steps = world.regions.steps(region);
    let linked = |key: &Key| match *key {
        Key::Attack(g) => steps[g].is_some_and(|s| s <= combat.linked_region_distance),
        _ => false,
    };
    (picture.organizations.iter())
        .filter(|&&o| planner.serving_of(o).is_some_and(linked))
        .map(|&o| {
            let share = match world.buildable(o).is_empty() {
                true => 1.0,
                false => combat.penalty_to_builder_cv,
            };
            combat_value(world, Piece::Organization(o)) * share
        })
        .sum()
}

/// How much a fight with `ratio` of its strength to what it's up
/// against wants more.
fn need(r: &Recruiting, ratio: f32) -> f32 {
    if ratio < 1.0 {
        libm::powf(
            ratio * r.recruit_by_air_ratio_under_one_multiplier,
            r.recruit_by_air_ratio_under_one_exponent,
        )
    } else if ratio > 1.0 {
        libm::powf(
            r.recruit_by_air_ratio_over_one_multiplier / ratio,
            r.recruit_by_air_ratio_over_one_exponent,
        )
    } else {
        1.0
    }
}

/// The region near `to`, on its island, a drop goes into: the safest
/// for it, give or take.
fn drop_region(planner: &mut Planner, picture: &Picture, to: usize, r: &Recruiting) -> usize {
    let regions = &picture.world.regions;
    // Land joined to it, or for a fight over water, water.
    let ground = |n: usize| (regions.regions[n].island, regions.kind(n));
    let steps = regions.steps_through(to, |n| ground(n) == ground(to));
    let (min, max) = (
        r.recruit_by_air_target_search_min_ratio,
        r.recruit_by_air_target_search_max_ratio,
    );
    let mut best: Option<(f32, usize)> = None;
    for (region, s) in steps.iter().enumerate() {
        if !s.is_some_and(|s| s <= r.recruit_by_air_target_search_depth) {
            continue;
        }
        let ratio = influence(picture, region, min, max).clamp(min, max);
        let score = ratio * r.recruit_by_air_target_search_ratio_multiplier
            + planner.fuzz(r.recruit_by_air_target_search_fuzziness);
        if score > 0.0 && best.is_none_or(|(b, _)| score > b) {
            best = Some((score, region));
        }
    }
    best.map_or(to, |(_, region)| region)
}

/// The region of the main island something sent from `from` lands in:
/// the nearest it can get to, away from the enemy and by its side's
/// buildings.
pub(super) fn landing(picture: &Picture, from: [f32; 2], r: &Recruiting) -> Option<usize> {
    let world = picture.world;
    let regions = &world.regions;
    let home = picture.region(from);
    // Its own land mass, or for one on water, its own body of water.
    let shore = |n: usize| match home {
        Some(h) if regions.kind(h) == RegionKind::Water => {
            regions.kind(n) == RegionKind::Water
                && world
                    .pathing
                    .joined(Domain::Naval, from, regions.regions[n].centre)
        }
        Some(h) => {
            regions.regions[h].island.is_some()
                && regions.regions[n].island == regions.regions[h].island
        }
        None => false,
    };
    let mut best: Option<(f32, usize)> = None;
    for &region in regions.main_island() {
        let mut cost = crate::distance(from, picture.centre(region));
        if !(regions.regions[region].neighbours.iter()).any(|&(n, _)| shore(n)) {
            cost += UNREACHABLE;
        }
        let ours = picture.friendly[region] + picture.friendly_static[region];
        let theirs = picture.enemy[region] + picture.enemy_static[region];
        cost += ((theirs - ours) * r.landing_location_influence_multiplier).clamp(
            r.landing_location_influence_floor,
            r.landing_location_influence_ceiling,
        );
        let built = (picture.buildings.iter())
            .any(|&b| picture.region(world.buildings[b].position) == Some(region));
        if built {
            cost -= r.landing_location_friendly_buildings_distance_modifier;
        }
        if best.is_none_or(|(b, _)| cost < b) {
            best = Some((cost, region));
        }
    }
    best.map(|(_, region)| region)
}

/// Whether what lands in `region` would come ashore among more of the
/// enemy's strength than its side can stand up to.
pub(super) fn risky(picture: &Picture, region: usize, r: &Recruiting) -> bool {
    let ours = picture.friendly[region] + picture.friendly_static[region];
    let theirs = picture.enemy[region] + picture.enemy_static[region];
    theirs > 0.0 && ours / theirs < r.non_combat_landing_min_influence
}

/// Where in `region` a drop of `template` comes down: a clear spot, in
/// supply if it needs it, or else the region's centre.
fn spot(planner: &mut Planner, picture: &Picture, template: &Id, region: usize) -> [f32; 2] {
    let world = picture.world;
    let needs_supply = world.economy_of(template).supply_required;
    let player = picture.player;
    let step = tgmap::pathing::CELL_SIZE;
    let fits = |at| world.clear_at(at) && (!needs_supply || world.supplied(player, at));
    find_spot(planner, world, region, step, fits).unwrap_or_else(|| picture.centre(region))
}
