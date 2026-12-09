//! Giving a saved game's organizations back the orders they were carrying
//! out and those they had queued ([saved-games#load-made-again]).
//!
//! [saved-games#load-made-again]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/saved-games.toml

use std::collections::HashMap;

use tgmap::{Carried, Orders};

use crate::{Command, Order, Piece, Shelled, World};

/// What a thing id names: an organization or building, or a unit of an
/// organization's.
#[derive(Clone, Copy)]
enum Named {
    Piece(Piece),
    Unit(usize),
}

impl World {
    /// Gives each organization, by thing id, the orders `orders` says it
    /// had: the one it was carrying out, then those it had queued.
    pub(crate) fn resume_orders(&mut self, orders: &HashMap<u32, Orders>) {
        let mut ids: Vec<&u32> = orders.keys().collect();
        // In the same order on every machine.
        ids.sort();
        let told = self.notices.len();
        let named = self.named_ids();
        for id in ids {
            let Some(&Named::Piece(Piece::Organization(r))) = named.get(id) else {
                continue;
            };
            let owner = self.organizations[r].owner;
            let o = &orders[id];
            let given =
                (o.current.iter().map(|c| (c, false))).chain(o.queued.iter().map(|c| (c, true)));
            for (carried, queued) in given {
                let Some(commands) = self.commands_for(&named, r, carried) else {
                    log::debug!("organization {id} can't carry on {carried:?}");
                    continue;
                };
                // The first of them it's able to carry out.
                let done = commands.into_iter().any(|c| {
                    let c = match queued {
                        true => Command::Queued {
                            command: Box::new(c),
                        },
                        false => c,
                    };
                    self.apply(owner, c).is_ok()
                });
                if !done {
                    log::debug!("organization {id} can't carry on {carried:?}");
                }
            }
        }
        // Orders given back aren't news to anyone.
        self.notices.truncate(told);
    }

    /// What each thing id names in the match.
    fn named_ids(&self) -> HashMap<u32, Named> {
        let units = (self.units.iter().enumerate()).map(|(u, unit)| (unit.id, Named::Unit(u)));
        let buildings = (self.buildings.iter().enumerate())
            .map(|(b, building)| (building.id, Named::Piece(Piece::Building(b))));
        let organizations = (self.organizations.iter().enumerate())
            .map(|(r, o)| (o.id, Named::Piece(Piece::Organization(r))));
        // A lone unit's id is its organization's too, which it's ordered as.
        units.chain(buildings).chain(organizations).collect()
    }

    /// What a regiment of its own aimed at `id` is aimed at: the
    /// organization or building, or the organization of a unit.
    fn piece_by_id(&self, named: &HashMap<u32, Named>, id: u32) -> Option<Piece> {
        match *named.get(&id)? {
            Named::Piece(p) => Some(p),
            Named::Unit(u) => Some(Piece::Organization(self.units[u].organization)),
        }
    }

    /// The commands that carry out `carried` for the organization at `r`,
    /// to be tried in turn; none where what it's aimed at is gone.
    fn commands_for(
        &self,
        named: &HashMap<u32, Named>,
        r: usize,
        carried: &Carried,
    ) -> Option<Vec<Command>> {
        let organization = r;
        Some(match *carried {
            Carried::Move { to, facing } => vec![Command::Move {
                organization,
                to,
                facing,
            }],
            Carried::Run { to, facing } => vec![Command::Run {
                organization,
                to,
                facing,
            }],
            Carried::Attack(to) => vec![Command::Attack { organization, to }],
            // Onto an enemy is an attack on it.
            Carried::MoveOnto(id) => {
                let piece = self.piece_by_id(named, id)?;
                vec![
                    self.pursuit(named, r, id)?,
                    Command::MoveOnto {
                        organization,
                        piece,
                    },
                ]
            }
            Carried::Pursue(id) => vec![self.pursuit(named, r, id)?],
            Carried::Guard { at, facing } => vec![Command::Guard {
                organization,
                to: at,
                facing,
            }],
            Carried::GuardThing(id) => vec![Command::GuardPiece {
                organization,
                piece: self.piece_by_id(named, id)?,
            }],
            Carried::Bombard(id) => {
                let target = match *named.get(&id)? {
                    Named::Piece(p) => Shelled::Thing(p),
                    Named::Unit(u) => Shelled::Unit(u),
                };
                vec![Command::Bombard {
                    organization,
                    target,
                }]
            }
            Carried::BombardPlace(at) => vec![Command::Bombard {
                organization,
                target: Shelled::Place(at),
            }],
            Carried::Explore(to) => vec![Command::Explore { organization, to }],
            Carried::Repair(id) => vec![Command::Repair {
                organization,
                piece: self.piece_by_id(named, id)?,
            }],
            Carried::Build {
                ref template,
                at,
                facing,
            } => vec![Command::Build {
                organization,
                template: template.clone(),
                at,
                facing,
            }],
            Carried::Unpack { at, facing } => vec![Command::Unpack {
                organization,
                at,
                facing,
            }],
        })
    }

    /// The organization at `r` going after the thing with id `id`: a unit
    /// itself, else the organization or building.
    fn pursuit(&self, named: &HashMap<u32, Named>, r: usize, id: u32) -> Option<Command> {
        let (enemy, unit) = match *named.get(&id)? {
            Named::Piece(p) => (p, None),
            Named::Unit(u) => (Piece::Organization(self.units[u].organization), Some(u)),
        };
        Some(Command::Pursue {
            organization: r,
            enemy,
            unit,
        })
    }
}

impl World {
    /// What the organization at `r` is carrying out and has queued, as a
    /// saved game keeps it: what it's aimed at by thing id.
    pub fn orders(&self, r: usize) -> Orders {
        let o = &self.organizations[r];
        Orders {
            current: self.current_order(r),
            queued: o.queue.iter().filter_map(|c| self.carried(c)).collect(),
        }
    }

    /// The thing id of `piece`.
    fn piece_id(&self, piece: Piece) -> u32 {
        match piece {
            Piece::Organization(r) => self.organizations[r].id,
            Piece::Building(b) => self.buildings[b].id,
        }
    }

    /// What the organization at `r` is carrying out, if anything.
    fn current_order(&self, r: usize) -> Option<Carried> {
        let o = &self.organizations[r];
        let t = &o.task;
        if let Some((at, facing)) = t.unpack_at {
            return Some(Carried::Unpack { at, facing });
        }
        if let Some(b) = &t.build {
            return Some(Carried::Build {
                template: b.template.clone(),
                at: b.at,
                facing: b.facing,
            });
        }
        if let Some(p) = t.mending {
            return Some(Carried::Repair(self.piece_id(p)));
        }
        if let Some(b) = &t.bombard {
            return Some(match b.target {
                Shelled::Thing(p) => Carried::Bombard(self.piece_id(p)),
                Shelled::Unit(u) => Carried::Bombard(self.units[u].id),
                Shelled::Place(at) => Carried::BombardPlace(at),
            });
        }
        if let Some(g) = &t.guard {
            return Some(match g.of {
                Some(p) => Carried::GuardThing(self.piece_id(p)),
                None => Carried::Guard {
                    at: g.post,
                    facing: g.facing,
                },
            });
        }
        if let Some(e) = &t.explore {
            return Some(Carried::Explore(e.point));
        }
        if let Some(p) = t.follow {
            return Some(Carried::MoveOnto(self.piece_id(p)));
        }
        let facing = Some(o.facing);
        // A fight on the way holds up where it's headed, which it takes up
        // again once done.
        let headed = t.resume.map_or(o.position, |(to, _)| to);
        match o.order {
            Order::Pursue(p) if t.onto_enemy => Some(Carried::MoveOnto(self.piece_id(p))),
            Order::Pursue(p) => Some(Carried::Pursue(match t.quarry {
                Some(u) => self.units[u].id,
                None => self.piece_id(p),
            })),
            Order::Run => Some(Carried::Run { to: headed, facing }),
            Order::Attack => Some(Carried::Attack(headed)),
            Order::Move => {
                if let Some(p) = &t.pending {
                    let facing = p.ordered.then_some(p.facing);
                    return Some(Carried::Move { to: p.to, facing });
                }
                if let Some(to) = t.rally {
                    return Some(Carried::Move { to, facing: None });
                }
                if let Some((to, facing)) = t.resume {
                    return Some(Carried::Move {
                        to,
                        facing: Some(facing),
                    });
                }
                (o.travelling || o.route_end.is_some()).then_some(Carried::Move {
                    to: o.position,
                    facing,
                })
            }
        }
    }

    /// The order a queued `command` gives, as a saved game keeps it.
    fn carried(&self, command: &Command) -> Option<Carried> {
        Some(match *command {
            Command::Move { to, facing, .. } => Carried::Move { to, facing },
            Command::Run { to, facing, .. } => Carried::Run { to, facing },
            Command::Attack { to, .. } => Carried::Attack(to),
            Command::Pursue { enemy, unit, .. } => Carried::Pursue(match unit {
                Some(u) => self.units[u].id,
                None => self.piece_id(enemy),
            }),
            Command::MoveOnto { piece, .. } => Carried::MoveOnto(self.piece_id(piece)),
            Command::Guard { to, facing, .. } => Carried::Guard { at: to, facing },
            Command::GuardPiece { piece, .. } => Carried::GuardThing(self.piece_id(piece)),
            Command::Bombard { target, .. } => match target {
                Shelled::Thing(p) => Carried::Bombard(self.piece_id(p)),
                Shelled::Unit(u) => Carried::Bombard(self.units[u].id),
                Shelled::Place(at) => Carried::BombardPlace(at),
            },
            Command::Explore { to, .. } => Carried::Explore(to),
            Command::Repair { piece, .. } => Carried::Repair(self.piece_id(piece)),
            Command::Build {
                ref template,
                at,
                facing,
                ..
            } => Carried::Build {
                template: template.clone(),
                at,
                facing,
            },
            Command::Unpack { at, facing, .. } => Carried::Unpack { at, facing },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{order, pursue, run, run_until, skirmish, world};
    use tgmap::{Domain, Pathing};

    /// The orders of `w`'s organization at `r`, given back to `fresh`'s.
    fn reload(w: &World, r: usize, mut fresh: World) -> World {
        let orders = HashMap::from([(w.organizations[r].id, w.orders(r))]);
        fresh.resume_orders(&orders);
        fresh
    }

    #[test]
    fn a_saved_move_and_its_queue_carry_on() {
        let pathing = || Pathing::uniform(40, Domain::Land);
        let mut w = world(pathing());
        let to = [30.0, 30.0];
        let next = [5.0, 30.0];
        order(
            &mut w,
            7,
            Command::Move {
                organization: 0,
                to,
                facing: None,
            },
        );
        let queued = Command::Guard {
            organization: 0,
            to: next,
            facing: None,
        };
        let queued = Command::Queued {
            command: Box::new(queued),
        };
        order(&mut w, 7, queued);
        run(&mut w, 1.0);
        let saved = w.orders(0);
        assert_eq!(
            saved.current,
            Some(Carried::Move {
                to,
                facing: Some(w.organizations[0].facing)
            })
        );
        assert_eq!(
            saved.queued,
            [Carried::Guard {
                at: next,
                facing: None
            }]
        );

        let mut loaded = reload(&w, 0, world(pathing()));
        assert_eq!(loaded.orders(0).queued, saved.queued);
        run_until(&mut loaded, 60.0, |w| {
            w.organizations[0].task.guard.is_some()
        });
        assert_eq!(
            loaded.organizations[0].task.guard.map(|g| g.post),
            Some(next)
        );
    }

    #[test]
    fn a_move_held_up_by_a_fight_saves_where_it_was_headed() {
        let mut w = world(Pathing::uniform(40, Domain::Land));
        let to = [30.0, 30.0];
        let facing = [0.0, 1.0];
        w.organizations[0].task.resume = Some((to, facing));
        assert_eq!(
            w.orders(0).current,
            Some(Carried::Move {
                to,
                facing: Some(facing)
            })
        );
        w.organizations[0].order = Order::Attack;
        assert_eq!(w.orders(0).current, Some(Carried::Attack(to)));
    }

    #[test]
    fn a_saved_pursuit_goes_on_after_the_same_enemy() {
        let mut w = skirmish();
        order(&mut w, 1, pursue(0, 1));
        let saved = w.orders(0);
        assert_eq!(saved.current, Some(Carried::Pursue(w.organizations[1].id)));

        let loaded = reload(&w, 0, skirmish());
        let enemy = Piece::Organization(1);
        assert_eq!(loaded.organizations[0].order, Order::Pursue(enemy));
    }

    #[test]
    fn a_saved_move_onto_a_friend_follows_it_and_onto_an_enemy_attacks_it() {
        let mut w = skirmish();
        let orders = |id| Orders {
            current: Some(Carried::MoveOnto(id)),
            queued: Vec::new(),
        };
        let enemy = w.organizations[1].id;
        w.resume_orders(&HashMap::from([(w.organizations[0].id, orders(enemy))]));
        assert!(matches!(
            w.organizations[0].order,
            Order::Pursue(Piece::Organization(1))
        ));

        let mut w = crate::testing::battle(
            &[1, 3],
            vec![
                crate::testing::soldier(vec![]),
                crate::testing::soldier(vec![]),
            ],
            crate::testing::at_war(),
        );
        let friend = w.organizations[1].id;
        w.resume_orders(&HashMap::from([(w.organizations[0].id, orders(friend))]));
        assert_eq!(w.organizations[0].task.follow, Some(Piece::Organization(1)));
    }

    #[test]
    fn an_idle_organization_saves_no_orders_and_unknown_ids_are_passed_over() {
        let mut w = skirmish();
        assert_eq!(w.orders(0), Orders::default());
        let gone = Orders {
            current: Some(Carried::Pursue(999)),
            queued: Vec::new(),
        };
        w.resume_orders(&HashMap::from([
            (w.organizations[0].id, gone),
            (998, Orders::default()),
        ]));
        assert_eq!(w.organizations[0].order, Order::Move);
    }
}
