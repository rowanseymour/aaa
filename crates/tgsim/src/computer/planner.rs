//! A computer player that plays by a profile: it keeps goals, weighs
//! them each time it plans, and carries out those that come out best.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tgdata::Id;
use tgdata::sai::{Ego, Profile};

use super::flares::{Heeded, Own, Watch};
use super::picture::{Known, Picture};
use super::{ComputerPlayer, air, bombarding, choosing, economy, fighting, flares, operations};
use crate::{Command, Piece, SECOND, World};

/// How near a unit already sent somewhere has to be headed to the place a
/// goal wants it for the order not to be given again.
pub(super) const STILL_HEADED: f32 = 10.0;

/// The ticks between thinks `seconds` apart, at least one.
fn period(seconds: f32) -> u64 {
    ((seconds.max(0.1) * SECOND as f32) as u64).max(1)
}

/// What a goal is about, which it keeps from think to think.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Key {
    Recruit(Id),
    Research(Id),
    Unpack(usize),
    Attach(usize),
    Construct(usize),
    Attack(usize),
    Defend(usize),
    /// Attacking a thing an ally flared.
    AttackThing(Piece),
    /// Defending a unit an ally flared.
    DefendThing(Piece),
    Explore(u32),
    Recover(usize),
    AirAttack(Piece),
    Bombard(Piece),
    GeneralPower,
}

/// What serves a goal: an organization, or an airfield's attack group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Member {
    Organization(usize),
    /// The attack group of the building at this index.
    AttackGroup(usize),
}

/// A goal as one planning think weighs it.
#[derive(Debug, Clone)]
pub(super) struct Goal {
    pub key: Key,
    /// The goal id its mood's weights go by, such as `RECRUIT`.
    pub kind: &'static str,
    pub priority: f32,
    /// The money it takes.
    pub cost: f32,
    pub work: Work,
}

/// What carrying a goal out takes.
#[derive(Debug, Clone)]
pub(super) enum Work {
    /// An order for no unit of its own, such as to recruit.
    Order(Command),
    /// Orders for no unit of its own, such as to use operations.
    Orders(Vec<Command>),
    /// One particular organization, given this order, or held where it is.
    Unit {
        organization: usize,
        order: Option<Command>,
    },
    /// Fighting units gathered at `to` in `region`, as many as `strength`
    /// asks for.
    Force {
        region: usize,
        to: [f32; 2],
        attack: bool,
        strength: Wanted,
    },
    /// The organization that likes exploring best, sent to explore at
    /// `to`.
    Explore { to: [f32; 2] },
    /// An airfield's attack group, sent at `target`, aimed at `at`: the
    /// target itself when it's seen, else where it was last.
    AirAttack {
        target: Piece,
        at: [f32; 2],
        seen: bool,
    },
    /// A bombarder already in reach of `target`, given the bombard order on
    /// it, or where it was last seen when it isn't.
    Bombard {
        target: Piece,
        at: [f32; 2],
        seen: bool,
    },
}

/// How much strength a fight wants, and how much its worth grows with it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Wanted {
    pub target: f32,
    pub enough: f32,
    pub exponent: f32,
    pub over: f32,
    /// Strength it has there without units of its own on the goal.
    pub given: f32,
}

impl Wanted {
    /// What a goal's priority is multiplied by with strength `c` on it.
    pub fn factor(&self, c: f32) -> f32 {
        let c = c + self.given;
        if c < self.target {
            libm::powf(c / self.target, self.exponent)
        } else if c >= self.enough || self.enough <= self.target {
            self.over
        } else {
            1.0 + (self.over - 1.0) * (c - self.target) / (self.enough - self.target)
        }
    }
}

/// A planner's mood, from [`Planner::held_ego`].
pub(super) struct HeldEgo {
    profile: Arc<Profile>,
    mood: usize,
}

impl std::ops::Deref for HeldEgo {
    type Target = Ego;

    fn deref(&self) -> &Ego {
        &self.profile.moods[self.mood]
    }
}

/// A computer player that plays by a profile from the data.
pub struct Planner {
    profile: Arc<Profile>,
    /// Its current mood, by index into the profile's.
    mood: usize,
    rng: u64,
    /// The tick of its next plan and reaction.
    next_plan: u64,
    next_react: u64,
    /// The share of a period early its second plan comes.
    stagger: f32,
    planned: u32,
    /// The tick it first thought.
    since: Option<u64>,
    /// The flares it heeds this think.
    pub(super) flares: Vec<Heeded>,
    /// The flares it placed for itself, and what it last saw of the match
    /// to tell when to place more.
    pub(super) own: Vec<Own>,
    watch: Watch,
    /// The random amount each goal carried out last think had.
    carried: HashMap<Key, f32>,
    /// The random amount each goal weighed this think has.
    pending: HashMap<Key, f32>,
    /// The goal each unit served last think.
    pub(super) serving: HashMap<Member, Key>,
    /// The tick until which each thing it sent an air attack at isn't
    /// attacked from the air again.
    pub(super) struck: HashMap<Piece, u64>,
    /// The order its general's operations are weighed in, by id, and where
    /// in it to draw again at the next think.
    pub(super) operations: Vec<Id>,
    pub(super) redraw_from: Option<usize>,
    /// The tick its side last saw enough of each region.
    pub(super) explored: Vec<u64>,
    /// The enemy things it saw.
    memory: Vec<Known>,
    /// The region each truck was last sent to unpack in.
    pub(super) unpacking: HashMap<usize, usize>,
    /// Where each organization it's sent to recover is headed.
    pub(super) recovering_at: HashMap<usize, [f32; 2]>,
    /// The building each region's construct goal settled on, and where.
    pub(super) sites: HashMap<usize, (Id, [f32; 2])>,
    /// The region each explore goal last chose.
    pub(super) exploring: HashMap<u32, usize>,
    /// The organizations it's pulled back from a losing fight.
    pub(super) retreating: HashSet<usize>,
    warned: bool,
}

impl Planner {
    /// A computer player playing by `profile`, drawing its chances from
    /// `seed`, its plans after the first coming `stagger` of a period
    /// early so that several don't plan together.
    pub fn new(profile: Arc<Profile>, seed: u64, stagger: f32) -> Planner {
        Planner {
            profile,
            mood: 0,
            rng: seed | 1,
            next_plan: 0,
            next_react: 0,
            stagger: stagger.clamp(0.0, 1.0),
            planned: 0,
            since: None,
            flares: Vec::new(),
            own: Vec::new(),
            watch: Watch::default(),
            carried: HashMap::new(),
            pending: HashMap::new(),
            serving: HashMap::new(),
            struck: HashMap::new(),
            operations: Vec::new(),
            redraw_from: None,
            explored: Vec::new(),
            memory: Vec::new(),
            unpacking: HashMap::new(),
            recovering_at: HashMap::new(),
            sites: HashMap::new(),
            exploring: HashMap::new(),
            retreating: HashSet::new(),
            warned: false,
        }
    }

    /// The goal the organization at `r` served last think.
    pub(super) fn serving_of(&self, r: usize) -> Option<&Key> {
        self.serving.get(&Member::Organization(r))
    }

    /// The region the fight a goal of `key` is about is in.
    pub(super) fn fight_region(world: &World, key: &Key) -> Option<usize> {
        match *key {
            Key::Attack(g) | Key::Defend(g) => Some(g),
            Key::AttackThing(piece) | Key::DefendThing(piece) => {
                world.regions.at(world.middle(piece))
            }
            _ => None,
        }
    }

    /// Whether goal `key` was carried out at its last planning think.
    pub(super) fn carried_out(&self, key: &Key) -> bool {
        self.carried.contains_key(key)
    }

    /// Every mood of its profile.
    pub(super) fn moods(&self) -> &[Ego] {
        &self.profile.moods
    }

    pub(super) fn explored_share(&self) -> f32 {
        self.profile.explored_share
    }

    pub(super) fn sends_air_attacks(&self) -> bool {
        self.profile.sends_air_attacks
    }

    /// The mood it's in.
    pub(super) fn ego(&self) -> &Ego {
        &self.profile.moods[self.mood]
    }

    /// The mood it's in, held apart from it so it can change while that's
    /// read.
    pub(super) fn held_ego(&self) -> HeldEgo {
        HeldEgo {
            profile: self.profile.clone(),
            mood: self.mood,
        }
    }

    /// The id of the mood it's in.
    pub fn mood(&self) -> Option<&Id> {
        self.profile.moods.get(self.mood)?.ids.as_ref()
    }

    /// A number from 0 up to 1.
    pub(super) fn chance(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A random index below `n`, which is more than 0.
    pub(super) fn index(&mut self, n: usize) -> usize {
        (self.chance() * n as f32) as usize % n
    }

    /// A random amount from 0 up to `most`.
    pub(super) fn fuzz(&mut self, most: f32) -> f32 {
        self.chance() * most.max(0.0)
    }

    /// Keeps its mood while the mood's filters hold, else picks another
    /// whose filters do.
    fn choose_mood(&mut self, picture: &Picture) {
        let rate = picture.money_rate();
        let fits = |ego: &Ego| {
            ego.filters.item.iter().all(|f| {
                let value = match f.stat.as_ref().map(Id::as_str) {
                    Some(s) if s.eq_ignore_ascii_case("money_rate") => rate,
                    // A statistic it doesn't keep doesn't rule a mood out.
                    _ => return true,
                };
                f.min <= value && value <= f.max
            })
        };
        if fits(self.ego()) {
            return;
        }
        let profile = self.profile.clone();
        let mut best: Option<(usize, f32)> = None;
        for (i, ego) in profile.moods.iter().enumerate() {
            if !fits(ego) {
                continue;
            }
            let score = ego.priority + self.fuzz(profile.ego_fuzziness);
            if best.is_none_or(|(_, b)| score > b) {
                best = Some((i, score));
            }
        }
        match best {
            Some((i, _)) => self.mood = i,
            None => {
                self.mood = 0;
                if !self.warned {
                    self.warned = true;
                    log::warn!("{}: no mood fits the match; keeping the first", profile.id);
                }
            }
        }
    }

    /// One planning think's orders.
    fn plan(&mut self, world: &World, player: u32) -> Vec<Command> {
        let mut memory = std::mem::take(&mut self.memory);
        let picture = Picture::new(world, player, &mut memory);
        self.memory = memory;
        self.choose_mood(&picture);
        let since = self.since.unwrap_or(world.ticks);
        let obey = self.ego().goal_engine.team_commands.obey_flare_priority;
        self.flares = flares::heeded(&picture, since, obey);
        self.flares.extend(flares::heeded_own(&picture, &self.own));
        self.retreating
            .retain(|&r| picture.organizations.contains(&r));
        log::debug!(
            "{player}: plans in {:?}, with {:.0} and {:.0} a minute",
            self.mood(),
            world.stockpile(player),
            picture.money_rate()
        );
        let mut goals = Vec::new();
        goals.extend(economy::goals(self, &picture));
        goals.extend(fighting::goals(self, &picture));
        goals.extend(air::goals(self, &picture));
        goals.extend(bombarding::goals(self, &picture));
        goals.extend(operations::goals(self, &picture));
        self.weigh(&mut goals);
        let mut orders = self.choose(&picture, goals);
        orders.truncate(self.profile.max_ge_commands);
        orders
    }

    /// Changes each goal's priority by its mood's weights and adds its
    /// random amount, dropping the idle, highest first.
    fn weigh(&mut self, goals: &mut Vec<Goal>) {
        let ego = self.held_ego();
        let (engine, settings) = (&ego.goal_engine, &ego.goal_engine.general_settings);
        goals.retain(|g| g.priority > 0.0);
        for goal in goals.iter_mut() {
            let weights = engine.weights(goal.kind);
            let (mut fuzziness, mut inertia) = (settings.fuzziness, settings.goal_inertia);
            if let Some(w) = weights {
                goal.priority = goal.priority * w.multiplier + w.bonus;
                if goal.priority < w.minimum {
                    goal.priority = 0.0;
                }
                if w.fuzziness >= 0.0 {
                    fuzziness = w.fuzziness;
                }
                if w.inertia >= 0.0 {
                    inertia = w.inertia;
                }
            }
            if goal.priority <= 0.0 {
                continue;
            }
            // A goal carried out last think keeps its random amount, with
            // the inertia on top.
            let (random, kept) = match self.carried.get(&goal.key) {
                Some(&kept) => (kept, inertia),
                None => (self.fuzz(fuzziness), 0.0),
            };
            goal.priority += random + kept;
            self.pending.insert(goal.key.clone(), random);
        }
        goals.retain(|g| g.priority > 0.0);
        goals.sort_by(|a, b| b.priority.total_cmp(&a.priority));
    }

    /// Shares units out among the goals and carries out those that come
    /// out best: the orders they give.
    fn choose(&mut self, picture: &Picture, goals: Vec<Goal>) -> Vec<Command> {
        let chosen = choosing::choose(self, picture, goals);
        self.carried = (chosen.carried.into_iter())
            .filter_map(|k| Some((k.clone(), *self.pending.get(&k)?)))
            .collect();
        self.pending.clear();
        self.serving = chosen.serving;
        // What's cut from the orders given wasn't sent.
        let given = self.profile.max_ge_commands;
        let until = air::struck_until(self, picture.world);
        let struck = chosen.struck.into_iter().filter(|&(_, n)| n <= given);
        self.struck.extend(struck.map(|(p, _)| (p, until)));
        for region in chosen.blocked {
            let flare = self.way_blocked(picture, region);
            log::debug!("{}: way blocked at region {region}", picture.player);
            flares::place(&mut self.own, flare, picture.world.ticks);
        }
        chosen.orders
    }

    /// Its own flare to attack `region`, which blocks a way to an attack:
    /// at a share of what the best target it knows there is worth.
    fn way_blocked(&self, picture: &Picture, region: usize) -> flares::Own {
        let engine = &self.ego().goal_engine;
        let n = &engine.internal_flares;
        let best = (picture.known.iter())
            .filter(|k| picture.region(k.at) == Some(region))
            .map(|k| fighting::piece_worth(self.ego(), picture, k.piece))
            .fold(0.0f32, f32::max);
        let priority = match best * n.occluded_target_flare_priority_mult {
            p if p > 0.0 => p,
            _ => engine.team_commands.obey_flare_priority,
        };
        let world = picture.world;
        flares::Own {
            asks: flares::Asks::Attack,
            on: None,
            at: world.regions.regions[region].centre,
            priority,
            additive: false,
            ends: world.ticks + crate::ticks_in(n.occluded_target_flare_duration),
        }
    }

    /// The period between plans, in ticks.
    fn plan_period(&self) -> u64 {
        period(self.ego().goal_engine.general_settings.think_frequency)
    }

    fn react_period(&self) -> u64 {
        period(self.ego().reactive_ai.think_frequency)
    }
}

impl ComputerPlayer for Planner {
    fn think(&mut self, world: &World, player: u32) -> Vec<Command> {
        // It begins once it's first asked, switched off or not, and sees
        // what happens all the while.
        self.since.get_or_insert(world.ticks);
        // With no moods it has no numbers, so watches with the defaults.
        let ego = self.profile.moods.get(self.mood);
        let numbers = ego
            .map(|e| e.goal_engine.internal_flares.clone())
            .unwrap_or_default();
        for flare in self.watch.look(world, player, &numbers) {
            log::debug!(
                "{player}: flares {:?} on {:?} at {:?}",
                flare.asks,
                flare.on,
                flare.at
            );
            flares::place(&mut self.own, flare, world.ticks);
        }
        // Switched off, it forgets nothing, and carries on once it's back.
        let off = !world.computer_may_play(player);
        if off || self.profile.moods.is_empty() || world.regions.regions.is_empty() {
            return Vec::new();
        }
        let mut orders = Vec::new();
        if world.ticks >= self.next_plan {
            orders.extend(self.plan(world, player));
            let period = self.plan_period();
            self.next_plan = world.ticks + period;
            if self.planned == 0 {
                self.next_plan -= (period as f32 * self.stagger) as u64;
            }
            self.planned += 1;
        }
        if world.ticks >= self.next_react {
            let mut reacted = fighting::react(self, world, player);
            reacted.truncate(self.profile.max_rai_commands);
            orders.extend(reacted);
            self.next_react = world.ticks + self.react_period();
        }
        orders
    }
}
