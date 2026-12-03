//! Playing World War II's world map from the console.

use bevy::prelude::*;
use tgdata::Id;
use tgsim::metagame::{ArmyId, Place, Side};

use super::verbs::Reply;
use crate::Data;
use crate::world_war::WorldWar;
use crate::world_war::map::{Selection, ShopOpen, pick};

/// Carries out `worldwar`'s words.
pub(super) fn world_war(world: &mut World, args: &[&str]) -> Reply {
    if !world.contains_resource::<WorldWar>() {
        return Err("no World War II campaign is being played".into());
    }
    let data = world.resource::<Data>().0.clone();
    let strings = data.strings();
    let war = world.resource::<WorldWar>();
    match args {
        [] | ["status"] => Ok(status(war)),
        ["territories", rest @ ..] => {
            let side = match rest {
                [] => None,
                [name] => Some(side(war, name)?),
                _ => return Err("territories takes at most a side".into()),
            };
            Ok(territories(war, side))
        }
        ["armies", rest @ ..] => {
            let place = match rest {
                [] => None,
                [name] => Some(war.campaign.rules.stands_for(territory(war, name)?)),
                _ => return Err("armies takes at most a territory".into()),
            };
            Ok(armies(war, place))
        }
        ["move", army_id, to] => {
            let (id, to) = (army(war, army_id)?, territory(war, to)?);
            let mut war = world.resource_mut::<WorldWar>();
            let player = war.player();
            let said = told(&mut war, |w| {
                w.tell(&strings, |c| c.command(player, id, to, None))
            })?;
            // The log leaves moves out, so say where the army is.
            let at = war.campaign.army(id).map(|a| a.at);
            Ok(match (said.is_empty(), at) {
                (true, Some(at)) => format!("army {id} in {}", war.territory_name(at)),
                _ => said,
            })
        }
        ["buy", what, id] => {
            let id = Id::from(*id);
            let mut war = world.resource_mut::<WorldWar>();
            let player = war.player();
            match *what {
                "army" => told(&mut war, |w| w.tell(&strings, |c| c.buy_army(player, &id))),
                "tech" => told(&mut war, |w| {
                    w.tell(&strings, |c| c.buy_technology(player, &id))
                }),
                _ => Err("buy takes army or tech, then its id".into()),
            }
        }
        ["upgrade", army_id, rest @ ..] => {
            let id = army(war, army_id)?;
            let mut war = world.resource_mut::<WorldWar>();
            let player = war.player();
            match rest {
                [] | ["all"] => told(&mut war, |w| {
                    w.tell(&strings, |c| c.upgrade_all(player, id))
                }),
                [division] => {
                    let division = Id::from(*division);
                    told(&mut war, |w| {
                        w.tell(&strings, |c| c.upgrade(player, id, &division))
                    })
                }
                _ => Err("upgrade takes an army, then a division or all".into()),
            }
        }
        ["endturn"] => {
            let mut war = world.resource_mut::<WorldWar>();
            let player = war.player();
            told(&mut war, |w| w.tell(&strings, |c| c.end_turn(player)))
        }
        ["select", what] => {
            let chosen = match (army(war, what), territory(war, what)) {
                (Ok(id), _) => Selection::Army(id),
                (_, Ok(place)) => {
                    let mut war = world.resource_mut::<WorldWar>();
                    pick(&mut war, Selection::Nothing, place, &strings)
                }
                (Err(_), Err(e)) => return Err(e),
            };
            *world.resource_mut::<Selection>() = chosen;
            Ok(String::new())
        }
        ["select"] => {
            *world.resource_mut::<Selection>() = Selection::Nothing;
            Ok(String::new())
        }
        ["shop"] => {
            let mut shop = world.resource_mut::<ShopOpen>();
            shop.0 = !shop.0;
            Ok(String::new())
        }
        _ => Err("no such worldwar command; help worldwar lists them".into()),
    }
}

/// Carries out an order, answering with what the log says came of it.
fn told<T, R>(war: &mut WorldWar, order: impl FnOnce(&mut WorldWar) -> Result<T, R>) -> Reply {
    let logged = war.log.len();
    let done = order(war).is_ok();
    let said: Vec<&str> = war.log[logged.min(war.log.len())..]
        .iter()
        .map(|l| l.text.as_str())
        .collect();
    match done {
        true => Ok(said.join("\n")),
        false if said.is_empty() => Err("not allowed now".into()),
        false => Err(said.join("\n")),
    }
}

fn status(war: &WorldWar) -> String {
    let c = &war.campaign;
    let (month, year) = c.date();
    let mut lines = vec![format!(
        "{} {month}/{year}, round {}: {}'s turn{}",
        war.definition.name,
        c.round,
        war.side_name(c.turn),
        match c.pending_battle() {
            Some(p) => format!(", battle pending in {}", war.territory_name(p)),
            None => String::new(),
        }
    )];
    for (side, state) in c.sides.iter().enumerate() {
        let rules = &c.rules.sides[side];
        let held = c.owners.iter().filter(|o| **o == Some(side)).count();
        let armies = c.armies.iter().filter(|a| a.owner == side).count();
        let player = if side == war.player() {
            " (player)"
        } else {
            ""
        };
        lines.push(format!(
            "{} {}{player}: money {} (+{}), {held} territories, {armies} armies",
            rules.id,
            rules.name,
            state.money,
            c.income(side),
        ));
    }
    if let Some(w) = c.winner {
        lines.push(format!("won by {}", war.side_name(w)));
    }
    lines.join("\n")
}

fn territories(war: &WorldWar, side: Option<Side>) -> String {
    let c = &war.campaign;
    let lines = (c.rules.territories.iter().enumerate())
        .filter(|(p, _)| side.is_none() || c.owners[*p] == side)
        .filter(|(p, _)| c.rules.stands_for(*p) == *p)
        .map(|(p, t)| {
            let owner = c.owners[p].map_or("none", |o| c.rules.sides[o].id.as_str());
            let armies = c.armies_in(p).count();
            format!(
                "{} {}: owner {owner}, production {}, {armies} armies",
                t.id, t.name, t.production
            )
        });
    lines.collect::<Vec<_>>().join("\n")
}

fn armies(war: &WorldWar, place: Option<Place>) -> String {
    let c = &war.campaign;
    let lines = (c.armies.iter())
        .filter(|a| place.is_none_or(|p| a.at == p))
        .map(|a| {
            let divisions: Vec<&str> = a.divisions.iter().map(|d| d.as_str()).collect();
            format!(
                "army {} {} of {} in {}, {} moves left, divisions {}",
                a.id,
                a.kind,
                c.rules.sides[a.owner].id,
                c.rules.territories[a.at].id,
                c.moves_left(a),
                divisions.join(" "),
            )
        });
    let lines: Vec<String> = lines.collect();
    match lines.is_empty() {
        true => "no armies".into(),
        false => lines.join("\n"),
    }
}

fn side(war: &WorldWar, name: &str) -> Result<Side, String> {
    let sides = &war.campaign.rules.sides;
    (sides.iter())
        .position(|s| s.id == Id::from(name))
        .ok_or_else(|| format!("no side {name}"))
}

fn territory(war: &WorldWar, name: &str) -> Result<Place, String> {
    (war.campaign.rules.place(&Id::from(name))).ok_or_else(|| format!("no territory {name}"))
}

fn army(war: &WorldWar, id: &str) -> Result<ArmyId, String> {
    let id: ArmyId = id
        .parse()
        .map_err(|_| format!("{id} isn't an army's number"))?;
    match war.campaign.army(id) {
        Some(_) => Ok(id),
        None => Err(format!("no army {id}")),
    }
}
