//! The buildings a map starts with, such as houses, bunkers and cities'
//! centres.

use std::collections::HashMap;

use tgck::map::{COMPONENTS, Thing};
use tgdata::{Body, DeployPoints, Fighter, Id, Ranges};

use crate::obstacle::Obstacle;
use crate::units::{Organization, emptied, facing, owner, ranges_of};

/// An owned object that can be hurt but not move and isn't an organization.
#[derive(Debug, Clone)]
pub struct Building {
    /// Its object's id, as in [`Map::things`](crate::Map::things).
    pub id: u32,
    pub template: Id,
    /// The owning [`Player::id`](crate::Player::id).
    pub owner: u32,
    pub position: [f32; 2],
    /// The way its model's -y axis points, a unit vector.
    pub facing: [f32; 2],
    pub fighter: Fighter,
    /// Its health as a fraction of its fighter's.
    pub health: f32,
    /// For a city's centre, how far around it the city reaches.
    pub zone: Option<f32>,
    /// For a city's centre, the ids of the buildings that make up the city
    /// and change hands with it.
    pub members: Vec<u32>,
    /// The ground it keeps movers off, if any.
    pub obstacle: Option<Obstacle>,
    /// Where what it recruits appears and goes, for one that recruits.
    pub deploy: Option<DeployPoints>,
    /// For one that defends itself, whether it was saved woken.
    pub awake: bool,
    /// For a relay, the stockpile the map stores, as a share of its most.
    pub stockpile: f32,
    /// The organization it stands in, as a Division HQ's building does,
    /// without its members: packing puts the truck in the building's
    /// place there.
    pub organization: Option<Box<Organization>>,
}

/// The owned objects that can be hurt but not move and aren't organizations,
/// placed on their own or standing in an organization, as a Division HQ's
/// building does while it's unpacked.
pub(crate) fn buildings(
    things: &[Thing],
    bodies: &HashMap<Id, Body>,
    fighters: &HashMap<Id, Fighter>,
    zones: &HashMap<Id, f32>,
    obstacles: &HashMap<u32, Obstacle>,
    deploy_points: &HashMap<Id, DeployPoints>,
    ranges: &HashMap<Id, Ranges>,
) -> Vec<Building> {
    in_organizations(things)
        .filter_map(|(t, owner, within)| {
            let owner = owner?;
            let template = crate::template_id(t);
            let fighter = fighters.get(&template)?;
            let moves = bodies.get(&template).is_some_and(|b| b.speed.is_some());
            let actor = t.actor()?;
            if moves || actor.organization().is_some() {
                return None;
            }
            let [x, y, _] = t.position;
            Some(Building {
                id: t.id,
                template: template.clone(),
                owner,
                position: [x, y],
                facing: facing(t),
                fighter: fighter.clone(),
                health: actor.body().map_or(1.0, |b| b.health),
                awake: actor.defender().is_some_and(|d| d.id >= 0),
                stockpile: actor.supply_stockpile().unwrap_or(0.0),
                zone: zones.get(&template).copied(),
                members: actor
                    .city()
                    .and_then(|c| c.buildings.clone())
                    .unwrap_or_default(),
                obstacle: obstacles.get(&t.id).cloned(),
                deploy: deploy_points.get(&template).copied(),
                organization: within
                    .map(|o| Box::new(emptied(o, owner, ranges_of(ranges, &o.template)))),
            })
        })
        .collect()
}

/// The placed objects and the members of their organizations, which stand
/// on the map as objects do, each with its owner: its own, else its
/// organization's.
pub(crate) fn standing(things: &[Thing]) -> impl Iterator<Item = (&Thing, Option<u32>)> {
    in_organizations(things).map(|(t, owner, _)| (t, owner))
}

/// Whether each awake defender's updatable id is one the map's UPDATABLES,
/// of `count` ids, has room for and no other component has: a map where
/// one isn't doesn't load.
pub(crate) fn check_defenders(things: &[Thing], count: u32) -> Result<(), String> {
    let defender = COMPONENTS.iter().position(|&c| c == "Defender");
    let mut others = HashMap::new();
    for (t, _) in standing(things) {
        let held = t.actor().map(|a| a.updatables()).unwrap_or_default();
        for (bit, id) in held {
            if id >= 0 && Some(bit as usize) != defender {
                others.insert(id, (t.id, COMPONENTS[bit as usize]));
            }
        }
    }
    let mut seen = HashMap::new();
    for (t, _) in standing(things) {
        let Some(id) = t.actor().and_then(|a| a.defender()).map(|d| d.id) else {
            continue;
        };
        if id < 0 {
            continue;
        }
        if id as u32 >= count {
            return Err(format!(
                "{}: defender updatable {id} isn't below {count}",
                t.id
            ));
        }
        if let Some(other) = seen.insert(id, t.id) {
            return Err(format!(
                "{}: defender updatable {id} is {other}'s too",
                t.id
            ));
        }
        if let Some((other, component)) = others.get(&id) {
            return Err(format!(
                "{}: defender updatable {id} is {other}'s {component} too",
                t.id
            ));
        }
    }
    Ok(())
}

/// [`standing`], with the organization each stands in, if any.
fn in_organizations(
    things: &[Thing],
) -> impl Iterator<Item = (&Thing, Option<u32>, Option<&Thing>)> {
    things.iter().flat_map(|t| {
        let within = owner(t);
        let members = t.members();
        let members = members
            .iter()
            .map(move |m| (m, owner(m).or(within), Some(t)));
        std::iter::once((t, within, None)).chain(members)
    })
}

#[cfg(test)]
mod tests {
    use tgck::map::{COMPONENTS, Component, Detail, State, Thing};

    use super::check_defenders;
    use crate::fixtures::placed;

    /// A building whose defender has updatable `id`.
    fn defender(thing: u32, id: i32) -> Thing {
        holding(thing, "Defender", id)
    }

    /// A building whose `component` has updatable `id`.
    fn holding(thing: u32, component: &str, id: i32) -> Thing {
        let mut t = placed(thing, "bunker", 1, None, None);
        let bit = COMPONENTS.iter().position(|&c| c == component).unwrap() as u32;
        let data = [1u32.to_le_bytes(), id.to_le_bytes()].concat();
        if let Detail::Actor(a) = &mut t.detail
            && let State::Decoded { components, .. } = &mut a.state
        {
            components.push(Component::Framed { bit, data });
        }
        t
    }

    #[test]
    fn a_map_whose_awake_defenders_dont_fit_its_updatables_doesnt_load() {
        let idle = [defender(1, -1), defender(2, -1)];
        assert_eq!(check_defenders(&idle, 0), Ok(()));
        assert_eq!(check_defenders(&[defender(1, 3)], 4), Ok(()));
        assert!(check_defenders(&[defender(1, 4)], 4).is_err());
        assert!(check_defenders(&[defender(1, 2), defender(2, 2)], 4).is_err());
        // Nor another kind of component's.
        assert!(check_defenders(&[defender(1, 2), holding(2, "HQ", 2)], 4).is_err());
        assert_eq!(
            check_defenders(&[defender(1, 2), holding(2, "HQ", 3)], 4),
            Ok(())
        );
    }
}
