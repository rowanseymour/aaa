//! The orders a saved game's organizations and lone units were carrying
//! out, and those they had queued, read from their minds
//! ([saved-state#orders-and-minds]).
//!
//! [saved-state#orders-and-minds]: ../../../docs/spec/saved-state.toml

use tgck::map::{
    ACTIVE, Command, ElementMind, ElementMindRest, Mind, NO_FACING, OrganizationMind,
    OrganizationMindRest, Thing,
};
use tgdata::Id;

/// An order, with what it's aimed at named by thing id.
#[derive(Debug, Clone, PartialEq)]
pub enum Carried {
    Move {
        to: [f32; 2],
        facing: Option<[f32; 2]>,
    },
    /// Moving onto a thing: next to a friend, or attacking an enemy.
    MoveOnto(u32),
    Run {
        to: [f32; 2],
        facing: Option<[f32; 2]>,
    },
    /// Attacking whatever it meets on its way to a place.
    Attack([f32; 2]),
    /// Going after a thing.
    Pursue(u32),
    Guard {
        at: [f32; 2],
        facing: Option<[f32; 2]>,
    },
    GuardThing(u32),
    Bombard(u32),
    BombardPlace([f32; 2]),
    Explore([f32; 2]),
    Repair(u32),
    Build {
        template: Id,
        at: [f32; 2],
        facing: [f32; 2],
    },
    Unpack {
        at: [f32; 2],
        facing: [f32; 2],
    },
    /// Wandering on its own, as a regiment that rampages does with
    /// nothing else to do ([saved-state#rampage-saved-states]): walking a
    /// leg to `leg` at `speed`, else resting, and whether it's calling
    /// back its members that are away. It's no order, so the mind holds
    /// none.
    ///
    /// [saved-state#rampage-saved-states]: ../../../docs/spec/saved-state.toml
    Rampage {
        leg: Option<[f32; 2]>,
        speed: f32,
        gathering: bool,
    },
}

/// What an organization or lone unit was doing, and what it had queued
/// after that.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Orders {
    pub current: Option<Carried>,
    pub queued: Vec<Carried>,
}

impl Orders {
    /// The orders `thing`'s mind holds, if it has one that holds any.
    pub fn of(thing: &Thing) -> Option<Orders> {
        Orders::of_mind(thing.actor()?.mind()?)
    }

    /// The orders `mind` holds, if it holds any. What it's carrying out
    /// is what its states say, top first, whatever order it holds
    /// ([saved-games#load-order-vs-states]); one at rest carries out
    /// nothing, and takes its queue in turn.
    ///
    /// [saved-games#load-order-vs-states]: ../../../docs/spec/saved-games.toml
    pub fn of_mind(mind: &Mind) -> Option<Orders> {
        let base = mind.base()?;
        let command = base.command.as_ref().and_then(Option::as_ref);
        let states = base.states.as_deref().unwrap_or_default();
        let current = match mind {
            Mind::Organization(m) => m.rest.as_ref().and_then(|rest| {
                (states.iter())
                    .take_while(|s| *s != "cai_sleep")
                    .find_map(|s| from_state(s, rest, command))
            }),
            Mind::Element(m) => m.rest.as_ref().and_then(|rest| {
                (states.iter())
                    .take_while(|s| *s != "uai_sleep")
                    .find_map(|s| from_unit_state(s, rest, command))
            }),
            // A plane's are its own ([`crate::Aloft`]).
            Mind::Aircraft(_) => return None,
        };
        let queued: Vec<Carried> = base.commands.iter().filter_map(from_command).collect();
        (current.is_some() || !queued.is_empty()).then_some(Orders { current, queued })
    }

    /// Writes these orders into a mind as the game keeps them: the order
    /// carried out with the state that carries it out and that state's
    /// values, every other state not in use, and the queue
    /// ([saved-games#save-mind-states]). A lone unit's order other than a
    /// move goes first in its queue, the unit at rest, which it takes up
    /// at once ([saved-games#load-order-without-states]).
    ///
    /// [saved-games#save-mind-states]: ../../../docs/spec/saved-games.toml
    /// [saved-games#load-order-without-states]: ../../../docs/spec/saved-games.toml
    pub fn put(&self, mind: &mut Mind) {
        let (current, queued) = match (&*mind, &self.current) {
            (Mind::Element(m), Some(c)) if !c.unit_state() || !unit_state_fits(m, c) => {
                (None, std::iter::once(c).chain(&self.queued).collect())
            }
            _ => (
                self.current.as_ref(),
                self.queued.iter().collect::<Vec<_>>(),
            ),
        };
        let state = match mind {
            Mind::Organization(OrganizationMind {
                rest: Some(rest), ..
            }) => {
                for activity in activities(rest) {
                    *activity = 0;
                }
                Some(match current {
                    Some(c) => c.put(rest),
                    None => {
                        rest.sleep_activity = ACTIVE;
                        "cai_sleep"
                    }
                })
            }
            Mind::Element(ElementMind {
                rest: Some(rest), ..
            }) => {
                for activity in unit_activities(rest) {
                    *activity = 0;
                }
                Some(match current.and_then(|c| c.put_unit(rest)) {
                    Some(state) => state,
                    None => {
                        rest.sleep_activity = ACTIVE;
                        "uai_sleep"
                    }
                })
            }
            _ => None,
        };
        let Some(base) = mind.base_mut() else {
            return;
        };
        base.commands = queued.into_iter().filter_map(Carried::command).collect();
        if base.command.is_some() {
            base.command = Some(current.and_then(Carried::command));
        }
        if let (Some(states), Some(state)) = (&mut base.states, state) {
            *states = vec![state.to_string()];
        }
    }
}

impl Carried {
    /// Whether a unit has a state of its own that carries it out
    /// ([saved-state#state-names]): a regiment's orders, such as guarding,
    /// it hasn't.
    ///
    /// [saved-state#state-names]: ../../../docs/spec/saved-state.toml
    fn unit_state(&self) -> bool {
        matches!(
            self,
            Carried::Move { .. }
                | Carried::Run { .. }
                | Carried::MoveOnto(_)
                | Carried::Pursue(_)
                | Carried::Repair(_)
                | Carried::Bombard(_)
                | Carried::BombardPlace(_)
                | Carried::Unpack { .. }
        )
    }

    /// Sets the values of the state that carries it out in a unit's
    /// `rest`, as its activity, and names that state; none where the
    /// mind is too old to have it. Only for one with a
    /// [state of its own](Carried::unit_state).
    fn put_unit(&self, rest: &mut ElementMindRest) -> Option<&'static str> {
        Some(match *self {
            Carried::Move { to, facing } | Carried::Run { to, facing } => {
                rest.move_activity = ACTIVE;
                rest.move_target = 0;
                rest.move_destination = to;
                rest.move_facing = facing.unwrap_or(NO_FACING);
                "uai_move"
            }
            Carried::MoveOnto(t) => {
                rest.move_activity = ACTIVE;
                rest.move_target = t;
                "uai_move"
            }
            Carried::Pursue(t) => {
                rest.kill_activity = ACTIVE;
                rest.kill_target = t;
                "uai_kill"
            }
            Carried::Repair(t) => {
                rest.repair_activity = ACTIVE;
                rest.repair_target = t;
                "uai_repair"
            }
            Carried::Bombard(_) | Carried::BombardPlace(_) => {
                let (target, at) = match *self {
                    Carried::Bombard(t) => (t, [0.0, 0.0]),
                    Carried::BombardPlace(at) => (0, at),
                    _ => unreachable!(),
                };
                *rest.bombard_activity.as_mut()? = ACTIVE;
                *rest.bombard_target.as_mut()? = target;
                *rest.bombard_location.as_mut()? = at;
                "uai_bombard"
            }
            Carried::Unpack { at, facing } => {
                *rest.unpack_activity.as_mut()? = ACTIVE;
                *rest.unpack_location.as_mut()? = at;
                if let Some(f) = &mut rest.unpack_facing {
                    *f = facing;
                }
                "uai_unpack"
            }
            _ => return None,
        })
    }

    /// The order as a mind's record of it; none for a rampage, which
    /// isn't one.
    fn command(&self) -> Option<Command> {
        let (name, target, at, facing) = match *self {
            Carried::Move { to, facing } => ("move", None, Some(to), facing),
            Carried::MoveOnto(t) => ("move", Some(t), None, None),
            Carried::Run { to, facing } => ("retreat", None, Some(to), facing),
            Carried::Attack(to) => ("kill", None, Some(to), None),
            Carried::Pursue(t) => ("kill", Some(t), None, None),
            Carried::Guard { at, facing } => ("guard", None, Some(at), facing),
            Carried::GuardThing(t) => ("guard", Some(t), None, None),
            Carried::Bombard(t) => ("bombard", Some(t), None, None),
            Carried::BombardPlace(at) => ("bombard", None, Some(at), None),
            Carried::Explore(to) => ("explore", None, Some(to), None),
            Carried::Repair(t) => ("repair", Some(t), None, None),
            Carried::Build { at, facing, .. } => ("construct", None, Some(at), Some(facing)),
            Carried::Unpack { at, facing } => ("unpack", None, Some(at), Some(facing)),
            Carried::Rampage { .. } => return None,
        };
        let mut command = Command::new(name);
        if let Some(t) = target {
            command.flags |= Command::TARGET;
            command.target = t;
        }
        if let Some(at) = at {
            command.flags |= Command::POSITION;
            command.position = at;
        }
        if let Some(f) = facing {
            command.flags |= Command::FACING;
            command.facing = f;
        }
        if let Carried::Build { template, .. } = self {
            command.template = template.to_string();
        }
        Some(command)
    }

    /// Sets the values of the state that carries it out in `rest`, as
    /// its activity, and names that state.
    fn put(&self, rest: &mut OrganizationMindRest) -> &'static str {
        match *self {
            Carried::Move { to, facing } | Carried::Run { to, facing } => {
                rest.move_activity = ACTIVE;
                rest.move_target = 0;
                rest.move_destination = to;
                rest.move_facing = facing.unwrap_or(NO_FACING);
                "cai_move"
            }
            Carried::MoveOnto(t) => {
                rest.move_activity = ACTIVE;
                rest.move_target = t;
                "cai_move"
            }
            Carried::Attack(to) => {
                rest.kill_activity = ACTIVE;
                rest.kill_target = 0;
                rest.move_destination = to;
                "cai_kill"
            }
            Carried::Pursue(t) => {
                rest.kill_activity = ACTIVE;
                rest.kill_target = t;
                "cai_kill"
            }
            Carried::Guard { at, facing } => {
                rest.guard_activity = ACTIVE;
                rest.guard_target = 0;
                rest.guard_location = at;
                rest.guard_facing = facing.unwrap_or([0.0, 0.0]);
                "cai_guard"
            }
            Carried::GuardThing(t) => {
                rest.guard_activity = ACTIVE;
                rest.guard_target = t;
                "cai_guard"
            }
            Carried::Bombard(t) => {
                rest.bombard_activity = ACTIVE;
                rest.bombard_target = t;
                "cai_bombard"
            }
            Carried::BombardPlace(at) => {
                rest.bombard_activity = ACTIVE;
                rest.bombard_target = 0;
                if let Some(l) = &mut rest.bombard_location {
                    *l = at;
                }
                "cai_bombard"
            }
            Carried::Explore(to) => {
                rest.explore_activity = ACTIVE;
                rest.explore_around = to;
                "cai_explore"
            }
            Carried::Repair(t) => {
                rest.repair_activity = ACTIVE;
                rest.repair_target = t;
                "cai_repair"
            }
            Carried::Build {
                ref template,
                at,
                facing,
            } => {
                rest.construct_activity = ACTIVE;
                rest.construct_template = template.to_string();
                rest.construct_location = at;
                if let Some(f) = &mut rest.construct_facing {
                    *f = facing;
                }
                "cai_construct"
            }
            Carried::Unpack { at, facing } => {
                // A mind too old to unpack keeps the order alone.
                if let (Some(a), Some(l)) = (&mut rest.unpack_activity, &mut rest.unpack_location) {
                    *a = ACTIVE;
                    *l = at;
                }
                if let Some(f) = &mut rest.unpack_facing {
                    *f = facing;
                }
                "cai_unpack"
            }
            Carried::Rampage {
                leg,
                speed,
                gathering,
            } => {
                rest.rampage_activity = ACTIVE;
                rest.rampage_gathering = u8::from(gathering);
                rest.move_speed = speed;
                match leg {
                    Some(to) => {
                        rest.move_activity = ACTIVE;
                        rest.move_target = 0;
                        rest.move_destination = to;
                    }
                    None => rest.sleep_activity = ACTIVE,
                }
                "cai_rampage"
            }
        }
    }
}

/// Every state's activity in an organization's mind.
fn activities(rest: &mut OrganizationMindRest) -> impl Iterator<Item = &mut u32> {
    [
        &mut rest.sleep_activity,
        &mut rest.rampage_activity,
        &mut rest.move_activity,
        &mut rest.kill_activity,
        &mut rest.bombard_activity,
        &mut rest.chasing_activity,
        &mut rest.construct_activity,
        &mut rest.repair_activity,
        &mut rest.guard_activity,
        &mut rest.regroup_activity,
        &mut rest.reform_activity,
        &mut rest.engage_activity,
        &mut rest.retreat_activity,
        &mut rest.rout_activity,
        &mut rest.explore_activity,
        &mut rest.join_activity,
        &mut rest.exhausted_activity,
    ]
    .into_iter()
    .chain(rest.siege_activity.as_mut())
    .chain(rest.unpack_activity.as_mut())
    .chain(rest.pack_activity.as_mut())
}

/// The state a unit's mind is in while it puts out what it carries.
const UNLOADING: &str = "uai_unload";

/// When a boat whose mind is `mind` puts its next passenger out, if it's
/// unloading ([saved-games#load-boat-carries-on]).
///
/// [saved-games#load-boat-carries-on]: ../../../docs/spec/saved-games.toml
pub fn unloading(mind: &Mind) -> Option<f32> {
    let Mind::Element(ElementMind {
        base: Some(base),
        rest: Some(rest),
        ..
    }) = mind
    else {
        return None;
    };
    let top = base.states.as_deref()?.first()?;
    top.eq_ignore_ascii_case(UNLOADING)
        .then_some(rest.unload_next)
        .flatten()
}

/// Sets a unit's `mind` unloading, its next passenger out at game time
/// `next`, in place of whatever else it was doing ([saved-games#save-boat]);
/// false, with nothing changed, for a mind too old to unload.
///
/// [saved-games#save-boat]: ../../../docs/spec/saved-games.toml
pub fn put_unloading(mind: &mut Mind, next: f32) -> bool {
    let Mind::Element(ElementMind {
        base: Some(base),
        rest: Some(rest),
        ..
    }) = mind
    else {
        return false;
    };
    if rest.unload_next.is_none() || rest.unload_activity.is_none() {
        return false;
    }
    for activity in unit_activities(rest) {
        *activity = 0;
    }
    (rest.unload_activity, rest.unload_next) = (Some(ACTIVE), Some(next));
    base.states = Some(vec![UNLOADING.into()]);
    true
}

/// The thing id a unit's `mind` names as its target, if any.
pub(crate) fn target(mind: &Mind) -> Option<u32> {
    let Mind::Element(ElementMind {
        base: Some(base), ..
    }) = mind
    else {
        return None;
    };
    (base.target != 0).then_some(base.target)
}

/// Names `ship` as the target of a ship's boat's `mind`, and, if
/// `home`, sets it joining that ship, on its way back to it, in place of
/// whatever else it was doing but its move ([saved-games#save-boat]);
/// false, with nothing changed, for a mind with no unit's states.
///
/// [saved-games#save-boat]: ../../../docs/spec/saved-games.toml
pub fn put_joining(mind: &mut Mind, ship: u32, home: bool) -> bool {
    let Mind::Element(ElementMind {
        base: Some(base),
        rest: Some(rest),
        ..
    }) = mind
    else {
        return false;
    };
    base.target = ship;
    if !home {
        return true;
    }
    let moving = rest.move_activity;
    for activity in unit_activities(rest) {
        *activity = 0;
    }
    (rest.move_activity, rest.join_activity, rest.join_target) = (moving, ACTIVE, ship);
    base.states = Some(vec!["uai_join".into()]);
    true
}

/// Whether `unit`'s mind is new enough to keep `carried` as its state.
fn unit_state_fits(unit: &ElementMind, carried: &Carried) -> bool {
    let mut rest = match &unit.rest {
        Some(rest) => rest.clone(),
        None => return false,
    };
    carried.put_unit(&mut rest).is_some()
}

/// Every state's activity in a unit's mind.
fn unit_activities(rest: &mut ElementMindRest) -> impl Iterator<Item = &mut u32> {
    [
        &mut rest.sleep_activity,
        &mut rest.move_activity,
        &mut rest.kill_activity,
        &mut rest.engage_activity,
        &mut rest.repair_activity,
        &mut rest.join_activity,
        &mut rest.reattach_activity,
    ]
    .into_iter()
    .chain(rest.bombard_activity.as_mut())
    .chain(rest.unpack_activity.as_mut())
    .chain(rest.unload_activity.as_mut())
    .chain(rest.deploy_activity.as_mut())
}

/// What a lone unit in the state named `state` is carrying out, from that
/// state's own values; none for a state that isn't an order's.
fn from_unit_state(
    state: &str,
    rest: &ElementMindRest,
    command: Option<&Command>,
) -> Option<Carried> {
    let facing = command.and_then(Command::facing).and_then(facing);
    let running = command.is_some_and(|c| c.name == "retreat");
    Some(match (state, rest.move_target) {
        ("uai_move", 0) if running => Carried::Run {
            to: rest.move_destination,
            facing,
        },
        ("uai_move", 0) => Carried::Move {
            to: rest.move_destination,
            facing,
        },
        ("uai_move", target) => Carried::MoveOnto(target),
        ("uai_kill", _) if rest.kill_target != 0 => Carried::Pursue(rest.kill_target),
        ("uai_repair", _) if rest.repair_target != 0 => Carried::Repair(rest.repair_target),
        ("uai_bombard", _) => match rest.bombard_target {
            Some(0) | None => Carried::BombardPlace(rest.bombard_location?),
            Some(target) => Carried::Bombard(target),
        },
        ("uai_unpack", _) => Carried::Unpack {
            at: rest.unpack_location?,
            facing: rest
                .unpack_facing
                .and_then(self::facing)
                .unwrap_or([0.0, 1.0]),
        },
        _ => return None,
    })
}

/// A facing that counts: not none, written as (0, 0) or (0, -1).
fn facing(f: [f32; 2]) -> Option<[f32; 2]> {
    (f != [0.0, 0.0] && f != [0.0, -1.0]).then_some(f)
}

/// What an organization in the state named `state` is carrying out, from
/// that state's own values; none for a state that isn't an order's, such
/// as resting or fighting.
fn from_state(
    state: &str,
    rest: &OrganizationMindRest,
    command: Option<&Command>,
) -> Option<Carried> {
    let ordered_facing = command.and_then(Command::facing).and_then(facing);
    Some(match state {
        "cai_move" => {
            let running = command.is_some_and(|c| c.name == "retreat");
            match rest.move_target {
                0 if running => Carried::Run {
                    to: rest.move_destination,
                    facing: ordered_facing,
                },
                0 => Carried::Move {
                    to: rest.move_destination,
                    facing: ordered_facing,
                },
                target => Carried::MoveOnto(target),
            }
        }
        "cai_kill" => match rest.kill_target {
            0 => Carried::Attack(rest.move_destination),
            target => Carried::Pursue(target),
        },
        "cai_chasing" if rest.chasing_target != 0 => Carried::Pursue(rest.chasing_target),
        "cai_guard" => match rest.guard_target {
            0 => Carried::Guard {
                at: rest.guard_location,
                facing: facing(rest.guard_facing),
            },
            target => Carried::GuardThing(target),
        },
        "cai_bombard" => match rest.bombard_target {
            0 => Carried::BombardPlace(rest.bombard_location.unwrap_or_default()),
            target => Carried::Bombard(target),
        },
        "cai_explore" => Carried::Explore(rest.explore_around),
        "cai_repair" if rest.repair_target != 0 => Carried::Repair(rest.repair_target),
        "cai_construct" => Carried::Build {
            template: Id::from(rest.construct_template.as_str()),
            at: rest.construct_location,
            facing: rest.construct_facing.and_then(facing).unwrap_or([0.0, 1.0]),
        },
        "cai_unpack" => Carried::Unpack {
            at: rest.unpack_location.unwrap_or_default(),
            facing: rest.unpack_facing.and_then(facing).unwrap_or([0.0, 1.0]),
        },
        "cai_rampage" => Carried::Rampage {
            leg: (rest.move_activity == ACTIVE).then_some(rest.move_destination),
            speed: rest.move_speed,
            gathering: rest.rampage_gathering != 0,
        },
        _ => return None,
    })
}

/// The order `command` gives, from its own values; none for one that
/// isn't carried on, such as `stop`.
fn from_command(command: &Command) -> Option<Carried> {
    let target = command.target();
    let at = command.position();
    let turn = command.facing().and_then(facing);
    Some(match (command.name.as_str(), target, at) {
        ("move", Some(t), _) => Carried::MoveOnto(t),
        ("move", None, Some(to)) => Carried::Move { to, facing: turn },
        ("retreat", _, Some(to)) => Carried::Run { to, facing: turn },
        ("kill", Some(t), _) => Carried::Pursue(t),
        ("kill", None, Some(to)) => Carried::Attack(to),
        ("guard", Some(t), _) => Carried::GuardThing(t),
        ("guard", None, Some(at)) => Carried::Guard { at, facing: turn },
        ("bombard", Some(t), _) => Carried::Bombard(t),
        ("bombard", None, Some(at)) => Carried::BombardPlace(at),
        ("explore", _, Some(to)) => Carried::Explore(to),
        ("repair", Some(t), _) => Carried::Repair(t),
        ("construct", _, Some(at)) if !command.template.is_empty() => Carried::Build {
            template: Id::from(command.template.as_str()),
            at,
            facing: turn.unwrap_or([0.0, 1.0]),
        },
        ("unpack", _, Some(at)) => Carried::Unpack {
            at,
            facing: turn.unwrap_or([0.0, 1.0]),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgck::map::{ElementMind, MindBase};

    fn every_order() -> Vec<Carried> {
        let (at, facing) = ([12.0, 34.0], [0.6, 0.8]);
        vec![
            Carried::Move {
                to: at,
                facing: Some(facing),
            },
            Carried::Move {
                to: at,
                facing: None,
            },
            Carried::MoveOnto(7),
            Carried::Run {
                to: at,
                facing: None,
            },
            Carried::Attack(at),
            Carried::Pursue(7),
            Carried::Guard {
                at,
                facing: Some(facing),
            },
            Carried::GuardThing(7),
            Carried::Bombard(7),
            Carried::BombardPlace(at),
            Carried::Explore(at),
            Carried::Repair(7),
            Carried::Build {
                template: "ger_depot".into(),
                at,
                facing,
            },
            Carried::Unpack { at, facing },
        ]
    }

    #[test]
    fn every_order_an_organization_carries_out_or_queues_reads_back() {
        for current in every_order() {
            let orders = Orders {
                current: Some(current.clone()),
                queued: every_order(),
            };
            let mut mind = Mind::Organization(OrganizationMind::default());
            orders.put(&mut mind);
            assert_eq!(Orders::of_mind(&mind), Some(orders), "{current:?}");
        }
    }

    #[test]
    fn an_organization_carrying_out_nothing_rests_and_reads_as_no_orders() {
        let mut mind = Mind::Organization(OrganizationMind::default());
        Orders {
            current: Some(Carried::Explore([1.0, 2.0])),
            queued: Vec::new(),
        }
        .put(&mut mind);
        Orders::default().put(&mut mind);
        let Mind::Organization(m) = &mind else {
            unreachable!()
        };
        let rest = m.rest.as_ref().unwrap();
        assert_eq!((rest.sleep_activity, rest.explore_activity), (ACTIVE, 0));
        assert_eq!(
            m.base.as_ref().unwrap().states,
            Some(vec!["cai_sleep".to_string()])
        );
        assert_eq!(Orders::of_mind(&mind), None);
    }

    #[test]
    fn a_rampage_holds_no_order_and_shows_walking_or_resting_by_its_blocks() {
        let rampage = |leg| Carried::Rampage {
            leg,
            speed: 2.5,
            gathering: leg.is_none(),
        };
        for leg in [Some([7.0, 8.0]), None] {
            let orders = Orders {
                current: Some(rampage(leg)),
                queued: Vec::new(),
            };
            let mut mind = Mind::Organization(OrganizationMind::default());
            orders.put(&mut mind);
            assert_eq!(Orders::of_mind(&mind), Some(orders), "{leg:?}");
            let Mind::Organization(m) = &mind else {
                unreachable!()
            };
            let base = m.base.as_ref().unwrap();
            assert_eq!(base.states, Some(vec!["cai_rampage".to_string()]));
            assert!(base.command.as_ref().is_none_or(Option::is_none));
            let rest = m.rest.as_ref().unwrap();
            let walking = (rest.move_activity, rest.sleep_activity);
            match leg {
                Some(_) => assert_eq!(walking, (ACTIVE, 0)),
                None => assert_eq!(walking, (0, ACTIVE)),
            }
            assert_eq!((rest.rampage_activity, rest.move_speed), (ACTIVE, 2.5));
            assert_eq!(rest.rampage_gathering, u8::from(leg.is_none()));
        }
    }

    #[test]
    fn a_state_decides_over_the_order_that_led_to_it() {
        // A move onto an enemy building, which the game carries out by
        // attacking it.
        let mut mind = OrganizationMind::default();
        let mut command = Command::new("move");
        (command.flags, command.target) = (Command::TARGET, 9);
        let base = mind.base.as_mut().unwrap();
        base.command = Some(Some(command));
        base.states = Some(vec!["cai_kill".into()]);
        let rest = mind.rest.as_mut().unwrap();
        (rest.kill_activity, rest.kill_target) = (ACTIVE, 9);
        let read = Orders::of_mind(&Mind::Organization(mind)).unwrap();
        assert_eq!(read.current, Some(Carried::Pursue(9)));
    }

    fn unit_mind() -> Mind {
        Mind::Element(ElementMind {
            version: 14,
            base: Some(MindBase::default()),
            rest: Some(ElementMindRest::empty(14)),
        })
    }

    #[test]
    fn a_ships_boat_names_its_ship_and_joins_it_only_on_its_way_home() {
        // `saved-games#save-boat`
        let mut mind = unit_mind();
        assert_eq!(target(&mind), None);
        assert!(put_joining(&mut mind, 7, false));
        assert_eq!(target(&mind), Some(7));
        let Mind::Element(m) = &mind else {
            unreachable!()
        };
        assert_eq!(m.rest.as_ref().unwrap().join_activity, 0);
        Orders {
            current: Some(Carried::Move {
                to: [1.0, 2.0],
                facing: None,
            }),
            queued: Vec::new(),
        }
        .put(&mut mind);
        assert!(put_joining(&mut mind, 7, true));
        let Mind::Element(m) = &mind else {
            unreachable!()
        };
        let base = m.base.as_ref().unwrap();
        assert_eq!(base.states, Some(vec!["uai_join".to_string()]));
        let rest = m.rest.as_ref().unwrap();
        let joining = (rest.join_activity, rest.join_target, rest.move_activity);
        assert_eq!(joining, (ACTIVE, 7, ACTIVE));
        assert_eq!(target(&mind), Some(7));
    }

    #[test]
    fn a_boat_put_unloading_reads_back_as_unloading_and_carrying_out_nothing() {
        let mut mind = unit_mind();
        Orders {
            current: Some(Carried::Move {
                to: [1.0, 2.0],
                facing: None,
            }),
            queued: Vec::new(),
        }
        .put(&mut mind);
        assert_eq!(unloading(&mind), None);
        assert!(put_unloading(&mut mind, 12.5));
        assert_eq!(unloading(&mind), Some(12.5));
        let Mind::Element(m) = &mind else {
            unreachable!()
        };
        let rest = m.rest.as_ref().unwrap();
        assert_eq!(
            (rest.unload_activity, rest.move_activity),
            (Some(ACTIVE), 0)
        );
        assert_eq!(Orders::of_mind(&mind).and_then(|o| o.current), None);
        // One too old to unload is left as it is.
        let mut old = Mind::Element(ElementMind {
            version: 10,
            base: Some(MindBase::default()),
            rest: Some(ElementMindRest::empty(10)),
        });
        assert!(!put_unloading(&mut old, 12.5));
        assert_eq!(unloading(&old), None);
    }

    #[test]
    fn an_order_at_rest_isnt_carried_out_but_one_under_a_fight_is() {
        let mut mind = OrganizationMind::default();
        let mut command = Command::new("move");
        (command.flags, command.position) = (Command::POSITION, [5.0, 6.0]);
        let base = mind.base.as_mut().unwrap();
        base.command = Some(Some(command));
        base.states = Some(vec!["cai_sleep".into()]);
        mind.rest.as_mut().unwrap().move_destination = [5.0, 6.0];
        let mut mind = Mind::Organization(mind);
        assert_eq!(Orders::of_mind(&mind), None);

        let base = mind.base_mut().unwrap();
        base.states = Some(vec!["cai_engage".into(), "cai_move".into()]);
        let read = Orders::of_mind(&mind).unwrap();
        assert_eq!(
            read.current,
            Some(Carried::Move {
                to: [5.0, 6.0],
                facing: None
            })
        );
    }

    #[test]
    fn a_lone_units_move_reads_back_and_its_other_orders_wait_first_in_its_queue() {
        for current in every_order() {
            let orders = Orders {
                current: Some(current.clone()),
                queued: vec![Carried::Explore([1.0, 1.0])],
            };
            let mut mind = unit_mind();
            orders.put(&mut mind);
            let read = Orders::of_mind(&mind).unwrap();
            if current.unit_state() {
                assert_eq!(read, orders);
            } else {
                assert_eq!(read.current, None);
                assert_eq!(read.queued, [current, Carried::Explore([1.0, 1.0])]);
                assert_eq!(
                    mind.base().unwrap().states,
                    Some(vec!["uai_sleep".to_string()])
                );
            }
        }
    }
}
