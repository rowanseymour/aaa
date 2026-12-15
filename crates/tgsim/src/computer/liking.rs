//! How much a computer player's mood likes things: their worth, its
//! `[ActorPriority]` for them and goals' preferences for units.

use tgdata::Id;
use tgdata::sai::{ActorPriority, Ego, GoalPriority};

use super::picture::Picture;
use crate::{Piece, World};

/// Whether something of `template` has the property `property`.
pub(super) fn has(world: &World, template: &Id, property: &Id) -> bool {
    (world.rules.kinds.get(template)).is_some_and(|k| {
        k.properties
            .iter()
            .any(|p| p.as_str().eq_ignore_ascii_case(property.as_str()))
    })
}

/// Whether any of `templates` is `actor` or has `property`, as an entry
/// naming one or the other asks.
fn matches(world: &World, templates: &[&Id], actor: Option<&Id>, property: Option<&Id>) -> bool {
    templates.iter().any(|t| {
        actor.is_some_and(|a| a.as_str().eq_ignore_ascii_case(t.as_str()))
            || property.is_some_and(|p| has(world, t, p))
    })
}

/// How many things of its own have `property` or are of one of
/// `templates`.
pub(super) fn owned(picture: &Picture, templates: &[&Id], property: Option<&Id>) -> usize {
    let world = picture.world;
    let organizations = (picture.organizations.iter()).map(|&r| Piece::Organization(r));
    let buildings = picture.buildings.iter().map(|&b| Piece::Building(b));
    let own = organizations.chain(buildings);
    own.filter(|&p| {
        let theirs = picture.templates(p);
        match property {
            Some(property) => theirs.iter().any(|t| has(world, t, property)),
            None => theirs.first().is_some_and(|t| templates.first() == Some(t)),
        }
    })
    .count()
}

/// What the mood's `[ActorPriority]` makes of a thing made of `templates`,
/// its own first: the best of the entries that apply, each its value less
/// its repeat penalty for each the side has, plus its one-time bonus if it
/// has none. For a thing that's `existing`, one fewer is counted and
/// there's no one-time bonus.
pub(super) fn priority(ego: &Ego, picture: &Picture, templates: &[&Id], existing: bool) -> f32 {
    let world = picture.world;
    let entries = &ego.goal_engine.actor_priority;
    (entries.iter())
        .filter(|e| applies(world, templates, e))
        .map(|e| entry_priority(e, picture, templates, existing))
        .max_by(f32::total_cmp)
        .unwrap_or(0.0)
}

/// Whether the priority entry `e` is for a thing made of `templates`.
fn applies(world: &World, templates: &[&Id], e: &ActorPriority) -> bool {
    matches(
        world,
        templates,
        e.actor_ids.as_ref(),
        e.property_ids.as_ref(),
    )
}

fn entry_priority(e: &ActorPriority, picture: &Picture, templates: &[&Id], existing: bool) -> f32 {
    let property = e
        .property_ids
        .as_ref()
        .filter(|_| e.count_all_property_actors);
    let mut n = owned(picture, templates, property);
    if existing {
        n = n.saturating_sub(1);
    }
    let once = match n == 0 && !existing {
        true => e.one_time_bonus,
        false => 0.0,
    };
    e.value - e.repeat_penalty * n as f32 + once
}

/// The most of a kind of thing, by `templates`, it recruits in one think.
pub(super) fn most_per_think(ego: &Ego, world: &World, templates: &[&Id]) -> u32 {
    let engine = &ego.goal_engine;
    let set = (engine.actor_priority.iter())
        .filter(|e| applies(world, templates, e))
        .map(|e| e.max_recruited_per_think)
        .find(|&m| m > 0);
    set.unwrap_or(engine.default_max_recruited_per_think)
}

/// A thing's worth, by `templates` (what it unpacks into, if anything,
/// among them): what it makes and uses of each resource, by how much the
/// side needs it, and its strength, scaled.
pub(super) fn worth(
    ego: &Ego,
    world: &World,
    balance: &crate::Balance,
    templates: &[&Id],
    unpacks: Option<&Id>,
    combat_value: f32,
) -> f32 {
    let own: Vec<&Id> = (templates.iter().copied())
        .filter(|t| Some(*t) != unpacks)
        .collect();
    let mut economic = economic(ego, world, balance, &own);
    // A packed building counts what it unpacks into, if that's worth more.
    if let Some(building) = unpacks {
        economic = economic.max(self::economic(ego, world, balance, &[building]));
    }
    scaled(ego, economic, combat_value)
}

/// What a thing's worth is scaled by at `at`, by how far that is from
/// its side's `centre` over the map's diagonal
/// ([computer-players#worth-distance]).
///
/// [computer-players#worth-distance]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/computer-players.toml
pub(super) fn distance_factor(
    ego: &Ego,
    world: &World,
    centre: Option<[f32; 2]>,
    at: [f32; 2],
) -> f32 {
    let size = world.pathing.size();
    let on_map = |p: [f32; 2]| p.iter().all(|c| (0.0..=size).contains(c));
    let Some(centre) = centre.filter(|&c| on_map(c) && on_map(at)) else {
        return 1.0;
    };
    let v = &ego.goal_engine.actor_value;
    let diagonal = size * std::f32::consts::SQRT_2;
    let near = 1.0 - crate::distance(at, centre) / diagonal;
    v.distance_mult_min + (v.distance_mult_max - v.distance_mult_min) * near
}

/// A thing's `economic` worth and its strength together, scaled.
fn scaled(ego: &Ego, economic: f32, combat_value: f32) -> f32 {
    let v = &ego.goal_engine.actor_value;
    let military = combat_value * v.military_cv_mult * v.military_value_scaling_mult;
    (economic + military) * v.scaling_mult
}

/// What `templates`' production less upkeep is worth to a side whose
/// economy stands at `balance`.
fn economic(ego: &Ego, world: &World, balance: &crate::Balance, templates: &[&Id]) -> f32 {
    let mut made = crate::economy::Amounts::default();
    for t in templates {
        if let Some(e) = world.rules.economies.get(*t) {
            for (r, a) in e.production.iter() {
                made.set(r.as_str(), made.get(r.as_str()) + a);
            }
            for (r, a) in e.upkeep.iter() {
                made.set(r.as_str(), made.get(r.as_str()) - a);
            }
        }
    }
    made_worth(ego, world, balance, &made)
}

/// What a side whose economy stands at `balance` makes of gaining `made`
/// a minute.
pub(super) fn made_worth(
    ego: &Ego,
    world: &World,
    balance: &crate::Balance,
    made: &crate::economy::Amounts,
) -> f32 {
    let rules = &world.rules.economy;
    let management = &ego.goal_engine.resource_management;
    let mut out = 0.0;
    for (resource, amount) in made.nonzero() {
        let stockpiled = rules.stockpiled().any(|s| s == resource);
        let now = balance.net.get(resource.as_str());
        let need = management.need(resource.as_str(), stockpiled);
        out += need.worth(now, now + amount);
    }
    out
}

/// What a goal's preferences make of one company on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Preference {
    /// What they add.
    pub value: f32,
    /// What they multiply by for this company alone.
    pub multiplier: f32,
    /// The entries, by place, that it matches and that multiply once
    /// for the whole goal however many companies match them.
    pub once: u64,
}

impl Default for Preference {
    fn default() -> Self {
        Preference {
            value: 0.0,
            multiplier: 1.0,
            once: 0,
        }
    }
}

/// What goal kind `kind`'s preferences make of the organization at `r`.
pub(super) fn preference(ego: &Ego, world: &World, kind: &str, r: usize) -> Preference {
    let mut out = Preference::default();
    let Some(weights) = ego.goal_engine.weights(kind) else {
        return out;
    };
    let o = &world.organizations[r];
    let members: Vec<&Id> = world
        .survivors(r)
        .map(|u| &world.units[u].template)
        .collect();
    for (i, p) in weights.actor_preference.iter().enumerate() {
        let fits = |t: &Id| matches(world, &[t], p.actor_ids.as_ref(), p.property_ids.as_ref());
        let own = fits(&o.template);
        let count = members.iter().filter(|t| fits(t)).count();
        if !own && count == 0 {
            continue;
        }
        // The company and each of its members that match.
        let each = own as i32 + count as i32;
        out.value += match p.count_value_once_per_company {
            true => p.value,
            false => p.value * each as f32,
        };
        match (
            p.count_multiplier_once_per_goal,
            p.count_multiplier_once_per_company,
        ) {
            // Past the mask's width an entry counts once per company
            // instead, which no data comes near.
            (true, _) if i < 64 => out.once |= 1 << i,
            (true, _) | (false, true) => out.multiplier *= p.multiplier,
            (false, false) => out.multiplier *= libm::powf(p.multiplier, each as f32),
        }
    }
    out
}

/// What a goal kind's `weights` multiply by once for the whole goal, its
/// companies having matched the entries in `once`.
pub(super) fn goal_multiplier(weights: Option<&GoalPriority>, once: u64) -> f32 {
    let Some(weights) = weights else {
        return 1.0;
    };
    (weights.actor_preference.iter().enumerate())
        .filter(|&(i, _)| i < 64 && once & (1 << i) != 0)
        .map(|(_, p)| p.multiplier)
        .product()
}

/// What travelling `seconds` on average to a goal leaves of its worth.
pub(super) fn travel_factor(ego: &Ego, seconds: f32) -> f32 {
    let t = &ego.goal_engine.travel_time;
    let share = (1.0 - 0.8 * seconds / t.max_travel_time.max(f32::MIN_POSITIVE)).max(0.2);
    libm::powf(share, t.travel_time_exponent)
}

/// Seconds the organization at `r` takes to reach `to`, over the regions'
/// travel distances.
pub(super) fn travel_time(picture: &Picture, r: usize, to: usize) -> f32 {
    let Some(from) = picture.region_of(r) else {
        return f32::INFINITY;
    };
    let distance = picture.travel(from)[to];
    distance / picture.world.organizations[r].speed.max(0.1)
}
