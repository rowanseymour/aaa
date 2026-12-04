//! What a computer player learns from recent deaths, and from things
//! leaving regions: `docs/spec/computer-players.toml#learning`.

use std::collections::{BTreeMap, HashMap};

use tgdata::Id;
use tgdata::sai::Learning;

use super::picture::{self, Picture};
use crate::{Piece, SECOND, Target, World};

/// Something noted at a time, worth so much.
#[derive(Debug, Clone, Copy)]
struct Note {
    worth: f32,
    at: u64,
}

/// A thing leaving a region.
#[derive(Debug, Clone, Copy)]
struct Departure {
    organization: usize,
    value: f32,
    at: u64,
}

/// What a computer player has learnt, which it keeps through its mood
/// changes.
#[derive(Debug, Default)]
pub(super) struct Memory {
    /// The number of the last death it read, once it's first looked.
    read: Option<u64>,
    /// Each kind's victories and losses.
    victories: HashMap<Id, Vec<Note>>,
    losses: HashMap<Id, Vec<Note>>,
    /// Each enemy thing's victories over its things.
    enemy: HashMap<Piece, Vec<Note>>,
    /// The region each organization was in when it last looked.
    was: HashMap<usize, usize>,
    /// Each region's departures, by side.
    departures: BTreeMap<(usize, u32), Vec<Departure>>,
}

/// Seconds from `at` to `now`.
fn age(at: u64, now: u64) -> f32 {
    now.saturating_sub(at) as f32 / SECOND as f32
}

/// What a note counts for at `now`: in full, or falling straight to 0
/// over `duration` when `scaled`.
fn weight(note: Note, now: u64, duration: f32, scaled: bool) -> f32 {
    match scaled {
        true => note.worth * (1.0 - age(note.at, now) / duration.max(f32::EPSILON)),
        false => note.worth,
    }
}

/// The weighted sum of `notes` no older than `duration`, and whether any
/// are.
fn sum(notes: &[Note], now: u64, duration: f32, scaled: bool) -> (f32, bool) {
    let kept = notes.iter().filter(|n| age(n.at, now) <= duration);
    kept.fold((0.0, false), |(s, _), &n| {
        (s + weight(n, now, duration, scaled), true)
    })
}

impl Memory {
    /// Learns from what's happened since it last looked, by `settings`.
    pub fn watch(&mut self, world: &World, player: u32, settings: &Learning) {
        self.learn_from_deaths(world, player, settings);
        self.watch_departures(world, settings);
        self.forget(world.ticks, settings);
    }

    fn learn_from_deaths(&mut self, world: &World, player: u32, settings: &Learning) {
        let now = world.ticks;
        let deaths = world.recent_deaths();
        // What died before it began isn't its to learn from.
        let last = deaths.last().map_or(0, |d| d.number);
        let read = *self.read.get_or_insert(last);
        self.read = Some(read.max(last));
        for death in deaths.iter().filter(|d| d.number > read) {
            if death.attacking <= 0.0 {
                continue;
            }
            let worth = 0.5 + 0.5 * death.value / death.attacking;
            let note = Note {
                worth,
                at: death.at,
            };
            // Each attacker as the thing it counts on the map, once.
            let mut credited: Vec<usize> = death
                .attackers
                .iter()
                .map(|&u| world.units[u].organization)
                .collect();
            credited.sort_unstable();
            credited.dedup();
            if death.owner == player {
                self.losses
                    .entry(death.kind.clone())
                    .or_default()
                    .push(note);
                for &r in &credited {
                    let notes = self.enemy.entry(Piece::Organization(r)).or_default();
                    notes.retain(|n| age(n.at, now) <= settings.cv_duration);
                    notes.push(note);
                }
            }
            for &r in &credited {
                if world.organizations[r].owner == player {
                    let kind = victor_kind(world, r);
                    self.victories.entry(kind).or_default().push(note);
                }
            }
        }
    }

    /// Notes each organization with combat value that's left a region,
    /// and strikes out the note of one come back.
    fn watch_departures(&mut self, world: &World, settings: &Learning) {
        let now = world.ticks;
        for r in 0..world.organizations.len() {
            let region = match picture::counted(world, r) {
                true => world.regions.at(world.centre(r)),
                false => None,
            };
            let Some(region) = region else {
                self.was.remove(&r);
                continue;
            };
            let owner = world.organizations[r].owner;
            let Some(left) = self.was.insert(r, region) else {
                continue;
            };
            if left == region {
                continue;
            }
            let value = picture::combat_value(world, Piece::Organization(r));
            if value <= 0.0 {
                continue;
            }
            if let Some(notes) = self.departures.get_mut(&(region, owner)) {
                notes.retain(|d| d.organization != r);
            }
            let notes = self.departures.entry((left, owner)).or_default();
            notes.push(Departure {
                organization: r,
                value,
                at: now,
            });
        }
        let duration = settings.defend_duration;
        // A side's notes in a region go together, once the newest is old.
        self.departures
            .retain(|_, notes| notes.last().is_some_and(|d| age(d.at, now) <= duration));
    }

    /// Forgets notes too old to count.
    fn forget(&mut self, now: u64, settings: &Learning) {
        let duration = settings.recruit_duration;
        let fresh = |n: &Note| age(n.at, now) <= duration;
        for notes in [&mut self.victories, &mut self.losses] {
            notes.retain(|_, v| {
                v.retain(fresh);
                !v.is_empty()
            });
        }
        self.enemy.retain(|_, v| {
            v.retain(fresh);
            !v.is_empty()
        });
    }

    /// How much it likes recruiting `kind`, from its victories and losses.
    pub fn recruit_factor(&self, kind: &Id, now: u64, settings: &Learning) -> f32 {
        let (duration, scaled) = (
            settings.recruit_duration,
            settings.recruit_scale_over_duration,
        );
        let none = Vec::new();
        let (w, won) = sum(
            self.victories.get(kind).unwrap_or(&none),
            now,
            duration,
            scaled,
        );
        let (l, lost) = sum(
            self.losses.get(kind).unwrap_or(&none),
            now,
            duration,
            scaled,
        );
        let floor = settings.floor(settings.recruit_floor);
        let ceiling = settings.ceiling(settings.recruit_ceiling);
        match (won, lost) {
            (false, false) => 1.0,
            (_, true) if l == 0.0 => ceiling,
            (true, false) => ceiling,
            (false, true) => floor,
            (true, true) => libm::powf(w / l, settings.recruit_exponent).clamp(floor, ceiling),
        }
    }

    /// How much stronger it rates the enemy thing `piece`, from what it's
    /// killed of its own.
    pub fn enemy_factor(&self, piece: Piece, now: u64, settings: &Learning) -> f32 {
        let Some(notes) = self.enemy.get(&piece) else {
            return 1.0;
        };
        let (s, any) = sum(
            notes,
            now,
            settings.recruit_duration,
            settings.cv_scale_over_duration,
        );
        if !any {
            return 1.0;
        }
        let ceiling = settings.ceiling(settings.cv_ceiling);
        libm::powf(1.0 + s, settings.cv_exponent).clamp(1.0, ceiling.max(1.0))
    }

    /// How much more it wants to defend `region`, from the enemy strength
    /// there and around it.
    pub fn defend_factor(
        &self,
        picture: &Picture,
        region: usize,
        enemy: &HashMap<usize, f32>,
        settings: &Learning,
    ) -> f32 {
        let regions = &picture.world.regions.regions;
        let mut reached = vec![region];
        let mut edge = vec![region];
        for _ in 0..settings.defend_depth {
            let mut next = Vec::new();
            for &r in &edge {
                for &(n, _) in &regions[r].neighbours {
                    if !reached.contains(&n) {
                        reached.push(n);
                        next.push(n);
                    }
                }
            }
            edge = next;
        }
        (reached.into_iter())
            .map(|r| {
                self.region_defend(picture, r, enemy.get(&r).copied().unwrap_or(0.0), settings)
            })
            .fold(1.0, f32::max)
    }

    /// One region's defend factor, with `enemy` the full-health strength
    /// of the enemy things in it.
    fn region_defend(&self, picture: &Picture, region: usize, enemy: f32, s: &Learning) -> f32 {
        let now = picture.world.ticks;
        let departed: f32 = (self.departures.range((region, 0)..=(region, u32::MAX)))
            .filter(|((_, side), _)| picture.enemy_of(*side))
            .flat_map(|(_, notes)| notes)
            .map(|d| {
                let note = Note {
                    worth: d.value,
                    at: d.at,
                };
                weight(note, now, s.defend_duration, s.cv_scale_over_duration)
            })
            .sum();
        let friendly = picture.friendly[region] + picture.friendly_static[region];
        let e = (enemy + departed - friendly).max(0.0);
        let ceiling = s.ceiling(s.defend_ceiling);
        libm::powf(1.0 + s.defend_multiplier * e, s.defend_exponent).clamp(1.0, ceiling.max(1.0))
    }
}

/// The kind a victory of the organization at `r` goes to: a regiment's
/// own, a lone unit's.
fn victor_kind(world: &World, r: usize) -> Id {
    let o = &world.organizations[r];
    match world.lone(r) {
        true => (o.units.first())
            .map_or_else(|| o.template.clone(), |&u| world.units[u].template.clone()),
        false => o.template.clone(),
    }
}

/// The full-health strength of the enemy things in each region, seen or
/// not.
pub(super) fn enemy_values(picture: &Picture) -> HashMap<usize, f32> {
    let world = picture.world;
    let mut out = HashMap::new();
    for r in 0..world.organizations.len() {
        if !picture::counted(world, r) || !picture.enemy_of(world.organizations[r].owner) {
            continue;
        }
        let value: f32 = (world.survivors(r)).map(|u| world.unit_value(u)).sum();
        if let Some(region) = picture.region_of(r) {
            *out.entry(region).or_default() += value;
        }
    }
    for (b, building) in world.buildings.iter().enumerate() {
        if !building.standing() || !picture.enemy_of(building.owner) {
            continue;
        }
        if let Some(region) = world.regions.at(building.position) {
            *out.entry(region).or_default() += world.target_value(Target::Building(b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(worth: f32, seconds_ago: u64, now: u64) -> Note {
        Note {
            worth,
            at: now - seconds_ago * SECOND,
        }
    }

    #[test]
    fn notes_weaken_with_age_when_scaled() {
        let now = 1000 * SECOND;
        let n = note(0.8, 90, now);
        assert!((weight(n, now, 180.0, true) - 0.4).abs() < 1e-4);
        assert_eq!(weight(n, now, 180.0, false), 0.8);
    }

    #[test]
    fn learning_factor_moves_the_bounds() {
        let settings = Learning {
            learning_factor: 0.5,
            ..Default::default()
        };
        assert_eq!(settings.floor(0.5), 0.75);
        assert_eq!(settings.ceiling(3.0), 2.0);
        let settings = Learning {
            learning_factor: 2.0,
            ..Default::default()
        };
        assert_eq!(settings.floor(0.5), 0.25);
        assert_eq!(settings.ceiling(3.0), 5.0);
        let off = Learning {
            learning_factor: 0.0,
            ..Default::default()
        };
        assert_eq!((off.floor(0.5), off.ceiling(3.0)), (1.0, 1.0));
    }

    #[test]
    fn a_kind_is_liked_by_its_victories_over_its_losses() {
        let now = 1000 * SECOND;
        let settings = Learning {
            recruit_ceiling: 1.0,
            ..Default::default()
        };
        let kind = Id::from("tank");
        let mut memory = Memory::default();
        assert_eq!(memory.recruit_factor(&kind, now, &settings), 1.0);
        memory.losses.insert(kind.clone(), vec![note(2.4, 10, now)]);
        assert_eq!(memory.recruit_factor(&kind, now, &settings), 0.5);
        memory
            .victories
            .insert(kind.clone(), vec![note(0.6, 10, now)]);
        let f = memory.recruit_factor(&kind, now, &settings);
        assert!((f - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3, "{f}");
        memory.losses.clear();
        assert_eq!(memory.recruit_factor(&kind, now, &settings), 1.0);
    }

    #[test]
    fn an_enemy_that_kills_is_rated_stronger() {
        let now = 1000 * SECOND;
        let settings = Learning {
            cv_scale_over_duration: false,
            ..Default::default()
        };
        let piece = Piece::Organization(3);
        let mut memory = Memory::default();
        assert_eq!(memory.enemy_factor(piece, now, &settings), 1.0);
        let notes = vec![note(0.75, 10, now), note(1.5, 20, now)];
        memory.enemy.insert(piece, notes);
        let f = memory.enemy_factor(piece, now, &settings);
        assert!((f - 2.282).abs() < 1e-3, "{f}");
    }
}
