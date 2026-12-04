//! The goals that fight: attacking and defending regions, recovering
//! hurt units and exploring; and the reactions between plans.

use std::collections::{BTreeMap, HashMap, HashSet};

use tgdata::sai::Ego;

use super::flares::{Asks, Heeded, mend_on, strongest};
use super::picture::{Picture, combat_value, counted, health_share, morale_share, ours};
use super::planner::{Goal, Key, Planner, STILL_HEADED, Wanted, Work};
use super::{learning, liking};
use crate::{Command, Order, Piece, Seen, World};

/// How many regions at random each explore goal weighs.
const EXPLORE_CANDIDATES: usize = 12;

/// What its fighting goals and reactions keep from think to think.
#[derive(Debug, Default)]
pub(super) struct Memory {
    /// Where each organization it's sent to recover is headed.
    recovering_at: HashMap<usize, [f32; 2]>,
    /// The region each explore goal last chose.
    exploring: HashMap<u32, usize>,
    /// The organizations it's pulled back from a losing fight.
    retreating: HashSet<usize>,
}

impl Memory {
    /// Whether it's pulled the organization at `r` back from a losing
    /// fight.
    pub fn retreating(&self, r: usize) -> bool {
        self.retreating.contains(&r)
    }

    /// Forgets the retreats of organizations not among `organizations`.
    pub fn keep_retreating(&mut self, organizations: &[usize]) {
        self.retreating.retain(|r| organizations.contains(r));
    }

    /// The region explore goal `n` last chose.
    #[cfg(test)]
    pub fn exploring(&self, n: u32) -> Option<usize> {
        self.exploring.get(&n).copied()
    }
}

pub(super) fn goals(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let mut out = attack(planner, picture);
    out.extend(attack_things(planner, picture));
    out.extend(defend(planner, picture));
    out.extend(defend_things(planner, picture));
    out.extend(recover(planner, picture));
    out.extend(explore(planner, picture));
    out
}

/// What a thing is worth attacking, or defending: its worth as its own
/// side reckons it, and how much the mood likes its kind.
pub(super) fn piece_worth(ego: &Ego, picture: &Picture, piece: Piece) -> f32 {
    let world = picture.world;
    let value = combat_value(world, piece);
    let templates = picture.templates(piece);
    let balance = picture.balance_of(world.piece_owner(piece));
    liking::worth(
        ego,
        world,
        &balance,
        &templates,
        picture.unpacks(piece),
        value,
    ) + liking::priority(ego, picture, &templates, true)
}

/// How much strength a fight in `region` wants, by the mood's curve for
/// attacking or defending.
fn wanted(ego: &Ego, picture: &Picture, region: usize, attack: bool) -> Wanted {
    let engine = &ego.goal_engine;
    let curve = if attack {
        &engine.offensive_cv
    } else {
        &engine.defensive_cv
    };
    let enemy = picture.enemy[region] + picture.enemy_static[region];
    let target = curve
        .min_cv_to_assign
        .max(enemy * curve.cv_advantage_target);
    let given = match !attack && curve.count_static_cv {
        true => picture.friendly_static[region],
        false => 0.0,
    };
    Wanted {
        target,
        enough: target * curve.cv_advantage_max,
        exponent: curve.cv_exponent_under_target,
        over: curve.cv_max_mult_over_target,
        given,
    }
}

/// A goal for each region holding enemy things it knows of, aimed at the
/// one worth most there.
fn attack(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let ego = planner.ego();
    let mut best: BTreeMap<usize, (f32, [f32; 2])> = BTreeMap::new();
    for known in &picture.known {
        let Some(region) = picture.region(known.at) else {
            continue;
        };
        let worth = piece_worth(ego, picture, known.piece);
        // One remembered, not seen, is looked for at the region's centre.
        let at = match known.seen {
            true => known.at,
            false => picture.centre(region),
        };
        if best.get(&region).is_none_or(|(w, _)| worth > *w) {
            best.insert(region, (worth, at));
        }
    }
    let linked = ego.goal_engine.combat.linked_region_distance;
    let flared: Vec<&Heeded> = (planner.flares.heeded().iter())
        .filter(|f| f.asks == Asks::Attack)
        .collect();
    let world = picture.world;
    (best.into_iter())
        .map(|(region, (worth, to))| {
            let steps = match flared.is_empty() {
                true => Vec::new(),
                false => world.regions.steps(region),
            };
            let near = (flared.iter().copied()).filter(|f| {
                f.region
                    .and_then(|g| steps.get(g).copied().flatten())
                    .is_some_and(|s| s <= linked)
            });
            (region, (worth + strongest(near), to))
        })
        .map(|(region, (priority, to))| Goal {
            key: Key::Attack(region),
            kind: "ATTACK_REGION",
            priority,
            cost: 0.0,
            work: Work::Force {
                region,
                to,
                attack: true,
                strength: wanted(ego, picture, region, true),
            },
        })
        .collect()
}

/// A goal for each region holding its things, weighed by the most
/// valuable of them and the threat to it.
fn defend(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let ego = planner.ego();
    let d = &ego.goal_engine.combat.defend_priority;
    let mut most: BTreeMap<usize, f32> = BTreeMap::new();
    let own = (picture.buildings.iter().map(|&b| Piece::Building(b))).chain(
        picture
            .organizations
            .iter()
            .map(|&r| Piece::Organization(r)),
    );
    for piece in own {
        let Some(region) = picture.region(picture.world.middle(piece)) else {
            continue;
        };
        let worth = piece_worth(ego, picture, piece);
        let entry = most.entry(region).or_insert(0.0);
        *entry = entry.max(worth);
    }
    // Defend flares on places and buildings feed their own region's goal,
    // and bring it alive where it has nothing to defend.
    let mut flared: BTreeMap<usize, Vec<&Heeded>> = BTreeMap::new();
    for f in planner.flares.heeded() {
        if f.asks != Asks::Defend || matches!(f.on, Some(Piece::Organization(_))) {
            continue;
        }
        if let Some(region) = f.region {
            flared.entry(region).or_default().push(f);
        }
    }
    let mut regions: Vec<usize> = most.keys().chain(flared.keys()).copied().collect();
    regions.sort_unstable();
    regions.dedup();
    let enemy = learning::enemy_values(picture);
    let mut out = Vec::new();
    for region in regions {
        let flares = flared.get(&region).map_or(&[][..], Vec::as_slice);
        let (priority, to) = match most.get(&region) {
            Some(&worth) => {
                let learnt =
                    (planner.learning).defend_factor(picture, region, &enemy, &ego.learning);
                let threat = defend_priority(picture, d, region, worth) * learnt;
                (threat, picture.centre(region))
            }
            None => {
                let Some(f) = flares
                    .iter()
                    .max_by(|a, b| a.priority.total_cmp(&b.priority))
                else {
                    continue;
                };
                (0.0, f.at)
            }
        };
        out.push(Goal {
            key: Key::Defend(region),
            kind: "DEFEND_REGION",
            priority: priority + strongest(flares.iter().copied()),
            cost: 0.0,
            work: Work::Force {
                region,
                to,
                attack: false,
                strength: wanted(ego, picture, region, false),
            },
        });
    }
    out
}

/// A region's defend priority, before flares, with `worth` the most its
/// things there are worth.
fn defend_priority(
    picture: &Picture,
    d: &tgdata::sai::DefendPriority,
    region: usize,
    worth: f32,
) -> f32 {
    let world = picture.world;
    let enemy = picture.enemy[region] + picture.enemy_static[region];
    let mut priority = libm::powf(worth.max(0.0), d.economic_value_exponent)
        * d.economic_value_multiplier
        + libm::powf(enemy, d.enemy_influence_exponent) * d.enemy_influence_multiplier
        + libm::powf(
            picture.enemy_border[region],
            d.enemy_border_influence_exponent,
        ) * d.enemy_border_influence_multiplier;
    let centre = picture.centre(region);
    let threatened = (0..world.units.len()).any(|u| {
        let unit = &world.units[u];
        picture.seen_units[u]
            && unit.alive()
            && picture.enemy_of(world.organizations[unit.organization].owner)
            && crate::within(unit.position, centre, d.enemy_forces_threat_distance)
    });
    if threatened {
        priority *= d.enemy_forces_bonus;
    }
    let friendly = picture.friendly[region] + picture.friendly_static[region];
    if enemy > 0.0 && (friendly <= 0.0 || enemy >= d.capture_risk_ratio * friendly) {
        priority *= d.capture_risk_bonus;
    }
    priority
}

/// A goal for each enemy thing flared for attack, by its allies since it
/// began or by itself, aimed at the thing where it was last known.
fn attack_things(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let ego = planner.ego();
    let mut flared: BTreeMap<Piece, Vec<&Heeded>> = BTreeMap::new();
    for f in planner.flares.heeded() {
        if let (Asks::Attack, Some(piece), true) = (f.asks, f.on, f.own_goal) {
            flared.entry(piece).or_default().push(f);
        }
    }
    let mut out = Vec::new();
    for (piece, flares) in flared {
        // Its own flare on a building it lost outlasts the building being
        // an enemy's.
        let world = picture.world;
        if world.left(piece) || !picture.enemy_of(world.piece_owner(piece)) {
            continue;
        }
        let known = picture.known.iter().find(|k| k.piece == piece);
        let worth = known.map_or(0.0, |_| piece_worth(ego, picture, piece));
        let to = known.map_or(flares[0].at, |k| k.at);
        let Some(region) = picture.region(to) else {
            continue;
        };
        out.push(Goal {
            key: Key::AttackThing(piece),
            kind: "ATTACK_ACTOR",
            priority: strongest(flares.iter().copied()) + worth,
            cost: 0.0,
            work: Work::Force {
                region,
                to,
                attack: true,
                strength: wanted(ego, picture, region, true),
            },
        });
    }
    out
}

/// A goal for each unit its allies flared for defence since it began,
/// sending units to it.
fn defend_things(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let ego = planner.ego();
    let world = picture.world;
    let mut flared: BTreeMap<usize, Vec<&Heeded>> = BTreeMap::new();
    for f in planner.flares.heeded() {
        if let (Asks::Defend, Some(Piece::Organization(r)), true) = (f.asks, f.on, f.own_goal) {
            flared.entry(r).or_default().push(f);
        }
    }
    let mut out = Vec::new();
    for (r, flares) in flared {
        if world.destroyed(r) {
            continue;
        }
        let piece = Piece::Organization(r);
        let to = world.centre(r);
        let Some(region) = picture.region(to) else {
            continue;
        };
        out.push(Goal {
            key: Key::DefendThing(piece),
            kind: "DEFEND_ACTOR",
            priority: strongest(flares.iter().copied()) + piece_worth(ego, picture, piece),
            cost: 0.0,
            work: Work::Force {
                region,
                to,
                attack: false,
                strength: wanted(ego, picture, region, false),
            },
        });
    }
    out
}

/// A goal for each hurt or shaken organization, to take it back into
/// supply.
fn recover(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let rec = planner.ego().goal_engine.recover.clone();
    let mut out = Vec::new();
    for &r in &picture.organizations {
        if !picture.fights(r) {
            continue;
        }
        let under_way = planner.serving_of(r) == Some(&Key::Recover(r));
        let retreating = planner.fighting.retreating(r);
        let health = picture.health(r);
        let morale = picture.morale(r);
        let mut priority: f32 = 0.0;
        if health < rec.max_hp || ((under_way || retreating) && health < 1.0) {
            priority =
                priority.max(rec.base_priority_hp * libm::powf(1.0 - health, rec.exponent_hp));
        }
        if morale < rec.max_morale || ((under_way || retreating) && morale < 1.0) {
            priority = priority
                .max(rec.base_priority_morale * libm::powf(1.0 - morale, rec.exponent_morale));
        }
        if priority <= 0.0 {
            continue;
        }
        priority += mend_on(planner.flares.heeded(), Piece::Organization(r));
        let order = recover_order(planner, picture, r);
        out.push(Goal {
            key: Key::Recover(r),
            kind: "RECOVER",
            priority,
            cost: 0.0,
            work: Work::Unit {
                organization: r,
                order,
            },
        });
    }
    out
}

/// Points tried round each supply provider for a unit to recover at.
const RECOVER_CANDIDATES: usize = 5;

/// The share of a provider's supply range those points lie within.
const RECOVER_REACH: f32 = 0.9;

/// What a point to recover at scores before its distance, the most its
/// distance takes off, and the most chance adds.
const RECOVER_BASE: f32 = 201.0;
const RECOVER_FARTHEST: f32 = 200.0;
const RECOVER_FUZZ: f32 = 40.0;

/// Where the organization at `r` goes to recover: nowhere if it's in
/// supply and nothing's fighting it, the place it chose before while that
/// holds, else the best of points round supply providers that are in its
/// side's supply. With none, it routs if it's fighting, else stops.
fn recover_order(planner: &mut Planner, picture: &Picture, r: usize) -> Option<Command> {
    let world = picture.world;
    let o = &world.organizations[r];
    let fought = !o.engaged.is_empty();
    if !fought && world.supplied(picture.player, world.centre(r)) {
        planner.fighting.recovering_at.remove(&r);
        return None;
    }
    let kept = (planner.fighting.recovering_at.get(&r).copied())
        .filter(|&at| !fought && world.supplied(picture.player, at));
    // Leaving a fight, it's measured from where the fight was.
    let from = match planner.serving_of(r).and_then(|k| fight_region(world, k)) {
        Some(g) => picture.centre(g),
        None => world.centre(r),
    };
    let chosen = kept.or_else(|| {
        let providers: Vec<(usize, f32)> = (0..world.buildings.len())
            .filter(|&b| {
                let building = &world.buildings[b];
                building.standing()
                    && !picture.enemy_of(building.owner)
                    && world.sides.friendly(picture.player, building.owner)
            })
            .filter_map(|b| Some((b, world.supply_range(b)?)))
            .collect();
        let mut best: Option<(f32, [f32; 2])> = None;
        for (b, range) in providers {
            let around = world.buildings[b].position;
            for _ in 0..RECOVER_CANDIDATES {
                let a = planner.chance() * std::f32::consts::TAU;
                let d = planner.chance() * RECOVER_REACH * range;
                let at = crate::at_angle(around, a, d);
                if !world.supplied(picture.player, at) {
                    continue;
                }
                let score = RECOVER_BASE - crate::distance(from, at).min(RECOVER_FARTHEST)
                    + planner.fuzz(RECOVER_FUZZ);
                if score > 0.0 && best.is_none_or(|(s, _)| score > s) {
                    best = Some((score, at));
                }
            }
        }
        best.map(|(_, at)| at)
    });
    match chosen {
        Some(to) => {
            planner.fighting.recovering_at.insert(r, to);
            let headed = crate::within(world.destination(r), to, STILL_HEADED);
            (!headed || fought).then_some(Command::Run {
                organization: r,
                to,
                facing: None,
            })
        }
        None if fought => Some(Command::Rout { organization: r }),
        None => Some(Command::Stop { organization: r }),
    }
}

/// The mood's deep explore goals, each sent to a region it knows least
/// about.
fn explore(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let world = picture.world;
    if world.fog.setting == tgdata::FogSetting::None {
        return Vec::new();
    }
    let kind = planner.ego().goal_engine.exploration.deep_goals.clone();
    let island = world.regions.main_island().to_vec();
    if island.is_empty() {
        return Vec::new();
    }
    let explore_flares = || (planner.flares.heeded().iter()).filter(|f| f.asks == Asks::Explore);
    let flare = strongest(explore_flares());
    // Explored or not, a flared region is a candidate.
    let mut flared: Vec<usize> = match kind.flare_region_bonus > 0.0 {
        true => explore_flares().filter_map(|f| f.region).collect(),
        false => Vec::new(),
    };
    flared.sort_unstable();
    flared.dedup();
    let mut out = Vec::new();
    for n in 0..kind.num_goals {
        let priority =
            (kind.base_priority - kind.repeat_penalty * n as f32).max(kind.min_priority) + flare;
        let before = planner.fighting.exploring.get(&n).copied();
        let mut candidates: Vec<usize> = (0..EXPLORE_CANDIDATES)
            .map(|_| *crate::pick(&island, planner.chance()).expect("not empty"))
            .collect();
        candidates.extend(before);
        candidates.extend(&flared);
        let mut best: Option<(f32, usize)> = None;
        for region in candidates {
            let centre = picture.centre(region);
            let mut score = match world.seen(picture.player, centre) {
                Seen::Unexplored => 2.0,
                Seen::Explored => 1.0,
                Seen::Visible => 0.0,
            };
            if before == Some(region) && score > 0.0 {
                score += 1.0;
            }
            if flared.contains(&region) {
                score += kind.flare_region_bonus;
            }
            score += planner.chance();
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, region));
            }
        }
        let Some((_, region)) = best else {
            continue;
        };
        planner.fighting.exploring.insert(n, region);
        out.push(Goal {
            key: Key::Explore(n),
            kind: "EXPLORE",
            priority,
            cost: 0.0,
            work: Work::Explore {
                to: picture.centre(region),
            },
        });
    }
    out
}

/// The reactions between plans: pulling back from losing fights and
/// setting units on enemies near the fights they were sent to.
pub(super) fn react(planner: &mut Planner, world: &World, player: u32) -> Vec<Command> {
    let mut fighting: Vec<usize> = (planner.serving_organizations())
        .filter(|&r| ours(world, player, r))
        .collect();
    fighting.sort_unstable();
    let mut orders = retreats(planner, world, player, &fighting);
    // Back to the fight once healed.
    let ego = planner.ego();
    let critical = ego.goal_engine.recover.critical_morale;
    let most_health = ego.reactive_ai.unit_retreat_max_health;
    planner.fighting.retreating.retain(|&r| {
        if !ours(world, player, r) {
            return false;
        }
        morale_share(world, r) <= critical || health_share(world, r) < most_health
    });
    orders.extend(pursuits(planner, world, player, &fighting));
    orders
}

/// The region the fight a goal of `key` is about is in.
fn fight_region(world: &World, key: &Key) -> Option<usize> {
    match *key {
        Key::Attack(g) | Key::Defend(g) => Some(g),
        Key::AttackThing(piece) | Key::DefendThing(piece) => world.regions.at(world.middle(piece)),
        _ => None,
    }
}

/// Whether the organization at `r` is an enemy of `player`'s on the map.
fn enemy(world: &World, player: u32, r: usize) -> bool {
    counted(world, r)
        && world.sides.relation(player, world.organizations[r].owner) == tgmap::Relation::Enemy
}

/// Orders pulling those of `fighting` back from fights they're losing,
/// to the nearest of their side's buildings that supplies.
fn retreats(planner: &mut Planner, world: &World, player: u32, fighting: &[usize]) -> Vec<Command> {
    let reacting = planner.ego().reactive_ai.clone();
    let mut orders = Vec::new();
    for &r in fighting {
        let o = &world.organizations[r];
        if o.engaged.is_empty() || planner.fighting.retreating(r) {
            continue;
        }
        if health_share(world, r) >= reacting.unit_retreat_max_health {
            continue;
        }
        let theirs: f32 = (o.engaged.iter()).map(|&p| combat_value(world, p)).sum();
        let ours = combat_value(world, Piece::Organization(r));
        if theirs > 0.0
            && ours / theirs < reacting.unit_retreat_cv_ratio
            && planner.chance() < reacting.unit_retreat_probability
        {
            planner.fighting.retreating.insert(r);
            let to = (0..world.buildings.len())
                .filter(|&b| {
                    let building = &world.buildings[b];
                    building.owner == player
                        && building.standing()
                        && world.supply_range(b).is_some()
                })
                .map(|b| world.buildings[b].position)
                .min_by(|a, b| {
                    let from = world.centre(r);
                    crate::distance(*a, from).total_cmp(&crate::distance(*b, from))
                });
            let run = to.map(|to| Command::Run {
                organization: r,
                to,
                facing: None,
            });
            orders.extend(run.filter(|c| world.check(player, c).is_ok()));
        }
    }
    orders
}

/// Orders setting those of `fighting` sent to attack or defend, and idle,
/// on the nearest enemy they can see near the fight they were sent to.
fn pursuits(planner: &Planner, world: &World, player: u32, fighting: &[usize]) -> Vec<Command> {
    let attack_distance = planner.ego().reactive_ai.attack_distance;
    let seen = world.sees_units(player);
    let mut orders = Vec::new();
    for &r in fighting {
        let o = &world.organizations[r];
        if planner.fighting.retreating(r) || !o.engaged.is_empty() {
            continue;
        }
        if matches!(o.order, Order::Pursue(_)) {
            continue;
        }
        let key = planner.serving_of(r);
        // A thing it was sent to attack is what it takes on.
        if let Some(&Key::AttackThing(Piece::Organization(e))) = key
            && enemy(world, player, e)
        {
            let pursue = Command::Pursue {
                organization: r,
                enemy: Piece::Organization(e),
                unit: None,
            };
            if world.check(player, &pursue).is_ok() {
                orders.push(pursue);
                continue;
            }
        }
        let Some(region) = key.and_then(|k| fight_region(world, k)) else {
            continue;
        };
        let steps = world.regions.steps(region);
        let near = |e: usize| {
            let at = world.centre(e);
            (world.regions.at(at))
                .and_then(|g| steps[g])
                .is_some_and(|s| s <= attack_distance)
        };
        let from = world.centre(r);
        let target = (0..world.organizations.len())
            .filter(|&e| enemy(world, player, e) && world.survivors(e).any(|u| seen[u]) && near(e))
            .filter(|&e| world.organizations[e].unpacks.is_none() || world.full_value(e) > 0.0)
            .min_by(|&a, &b| {
                crate::distance(world.centre(a), from)
                    .total_cmp(&crate::distance(world.centre(b), from))
            });
        if let Some(enemy) = target {
            let pursue = Command::Pursue {
                organization: r,
                enemy: Piece::Organization(enemy),
                unit: None,
            };
            if world.check(player, &pursue).is_ok() {
                orders.push(pursue);
            }
        }
    }
    orders
}
