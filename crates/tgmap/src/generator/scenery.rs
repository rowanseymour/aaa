//! The scenery lists each terrain scatters from once everything else is
//! placed, and its clearing from under what it would block.

use std::collections::HashMap;

use tgdata::{Id, Placing};

use super::Inputs;
use super::land::Land;
use super::placement::Object;
use crate::Obstacle;

/// A terrain's scenery, each with its weight.
#[derive(Debug, Default)]
pub struct Lists {
    pub ordinary: Vec<(Id, f32)>,
    pub primary: Vec<(Id, f32)>,
}

/// The scenery lists of every terrain on `land`, by terrain.
pub fn lists(land: &Land, inputs: &Inputs) -> HashMap<Id, Lists> {
    let mut out = HashMap::new();
    for swatch in &land.swatches {
        if !out.contains_key(&swatch.terrain) {
            out.insert(swatch.terrain.clone(), lists_for(&swatch.terrain, inputs));
        }
    }
    out
}

/// What isn't an actor, in load order, weighed under every biome that
/// lists `terrain`, so an object can be listed once per such biome.
fn lists_for(terrain: &Id, inputs: &Inputs) -> Lists {
    lists_of(terrain, &inputs.biomes, &inputs.placings)
}

fn lists_of(terrain: &Id, biomes: &[(Id, Vec<Id>)], placings: &[(Id, Placing)]) -> Lists {
    let mut lists = Lists::default();
    let biomes: Vec<&Id> = (biomes.iter())
        .filter(|(_, terrains)| terrains.contains(terrain))
        .map(|(id, _)| id)
        .collect();
    for (id, placing) in placings.iter().filter(|(_, p)| !p.actor) {
        for biome in &biomes {
            let (weight, primary) = placing.weight(biome, terrain);
            if weight <= 0.0 {
                continue;
            }
            match primary {
                true => lists.primary.push((id.clone(), weight)),
                false => lists.ordinary.push((id.clone(), weight)),
            }
        }
    }
    lists
}

/// Removes what doesn't block from under every static, blocking actor.
pub fn clear(objects: &mut Vec<Object>, inputs: &Inputs) {
    let footprints: Vec<Obstacle> = (objects.iter())
        .filter(|o| inputs.placing(&o.template).is_some_and(|p| p.actor))
        .filter_map(|o| {
            let body = inputs.bodies.get(&o.template).filter(|b| b.fixed)?;
            let shape = body.blocking?;
            Some(Obstacle {
                position: o.position,
                facing: o.facing,
                shape,
                soft: body.soft,
            })
        })
        .collect();
    objects.retain(|o| {
        let Some(body) = inputs.bodies.get(&o.template) else {
            return true;
        };
        if body.blocking.is_some() {
            return true;
        }
        let own = Obstacle::new(o.position, o.facing, body.shape);
        !footprints.iter().any(|f| f.overlaps(&own))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgdata::PlacingBiome;

    #[test]
    fn a_terrain_two_biomes_list_gets_an_object_twice() {
        let tree = Placing {
            actor: false,
            reactive: false,
            random_orientation: false,
            axis_locked: false,
            start_priority: 0,
            weight: -1.0,
            biomes: vec![
                PlacingBiome {
                    biome: Id::from("north"),
                    weight: Some(0.0),
                    terrains: Vec::new(),
                },
                // Listed again by a derived template: the later one wins.
                PlacingBiome {
                    biome: Id::from("north"),
                    weight: Some(0.0),
                    terrains: vec![(Id::from("forest"), Some(3.0), true)],
                },
                PlacingBiome {
                    biome: Id::from("south"),
                    weight: Some(2.0),
                    terrains: Vec::new(),
                },
            ],
            aspects: Vec::new(),
            scale: [1.0; 2],
        };
        let forest = Id::from("forest");
        let biomes = vec![
            (Id::from("north"), vec![forest.clone()]),
            (Id::from("south"), vec![forest.clone()]),
        ];
        let lists = lists_of(&forest, &biomes, &[(Id::from("tree"), tree)]);
        assert_eq!(lists.primary, [(Id::from("tree"), 3.0)]);
        assert_eq!(lists.ordinary, [(Id::from("tree"), 2.0)]);
    }
}
