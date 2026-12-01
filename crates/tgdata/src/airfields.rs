//! What a thing keeps aircraft for, a building such as an airfield or a
//! unit such as a carrier: the planes in its stock, which of them go out
//! together for each job, the runways they take off and land on, what an
//! air attack and air recon cost, and how far round it it defends itself.

use std::collections::{BTreeMap, HashMap};

use crate::{GameData, Id, defs};

/// A thing with a stock of aircraft, such as an airfield or a carrier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Airfield {
    /// The template of the plane each place in its stock holds, a place for
    /// each plane.
    pub stock: Vec<Id>,
    pub groups: Vec<AirGroup>,
    pub runway: Runway,
    /// What sending out an air attack costs, by resource.
    pub attack_cost: BTreeMap<Id, f32>,
    /// What sending out air recon costs, by resource.
    pub recon_cost: BTreeMap<Id, f32>,
    /// How near it an enemy has to come to be noticed as an intruder.
    pub guard_range: f32,
    /// How far from it an intruder has to go to be forgotten.
    pub guard_operational_range: f32,
}

/// Planes that go out together.
#[derive(Debug, Clone, PartialEq)]
pub struct AirGroup {
    /// The templates of the planes it takes.
    pub templates: Vec<Id>,
    /// The fewest that go out, and the most.
    pub fewest: usize,
    pub most: usize,
    /// The jobs it's sent on.
    pub jobs: Vec<AirJob>,
    /// Where each plane after the first flies from the first: across its
    /// way, along it and up.
    pub formation: Vec<[f32; 3]>,
}

/// What a group goes out for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirJob {
    /// An air attack.
    Offensive,
    /// Flying with an air attack.
    Escort,
    Recon,
    /// Seeing off what comes near its thing.
    Defensive,
}

impl AirJob {
    fn parse(word: &str) -> Option<AirJob> {
        match word.trim().to_ascii_uppercase().as_str() {
            "AIR_OFFENSIVE" => Some(AirJob::Offensive),
            "AIR_ESCORT" => Some(AirJob::Escort),
            "AIR_RECON" => Some(AirJob::Recon),
            "AIR_DEFENSIVE" => Some(AirJob::Defensive),
            _ => None,
        }
    }
}

/// Where planes take off and land, from the thing that keeps them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Runway {
    /// Where it starts from its thing's root node: x across its facing
    /// and y along it.
    pub offset: [f32; 2],
    /// How far above the ground or water planes taxi along it, beyond
    /// their own taxi height.
    pub height: f32,
    /// The way it runs in the same axes, a unit vector.
    pub orientation: [f32; 2],
    pub length: f32,
    /// Where planes wait to take off, in the same axes, how far above
    /// the ground or water they taxi there beyond their own taxi height,
    /// the way they face there, a unit vector, and how far they taxi
    /// straight out from it.
    pub hangar_offset: [f32; 2],
    pub hangar_height: f32,
    pub hangar_orientation: [f32; 2],
    pub hangar_length: f32,
    /// Seconds between planes taking off.
    pub delay: f32,
    /// The way planes land, for a runway they land on along a way of its
    /// own, such as a carrier's; others land along the take-off's.
    pub landing: Option<Landing>,
}

/// Where planes land on a runway with a way of its own for that, in the
/// same axes and with the same heights as [`Runway`]'s: where they touch
/// down, the way they run on from there and how far, and then where they
/// go to in its hangar, the way they face there and how far they taxi
/// along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Landing {
    pub offset: [f32; 2],
    pub height: f32,
    pub orientation: [f32; 2],
    pub length: f32,
    pub hangar_offset: [f32; 2],
    pub hangar_height: f32,
    pub hangar_orientation: [f32; 2],
    pub hangar_length: f32,
}

impl Default for Runway {
    fn default() -> Self {
        Runway {
            offset: [0.0; 2],
            height: 0.0,
            orientation: [0.0, 1.0],
            length: 0.0,
            hangar_offset: [0.0; 2],
            hangar_height: 0.0,
            hangar_orientation: [0.0, 1.0],
            hangar_length: 0.0,
            delay: 0.0,
            landing: None,
        }
    }
}

/// `[x, y]` as a unit vector, or along y for none.
fn unit(v: Option<[f32; 2]>) -> [f32; 2] {
    let [x, y] = v.unwrap_or([0.0, 1.0]);
    let length = (x * x + y * y).sqrt();
    match length > 0.0 {
        true => [x / length, y / length],
        false => [0.0, 1.0],
    }
}

impl Airfield {
    /// The first group sent on `job`.
    pub fn group(&self, job: AirJob) -> Option<&AirGroup> {
        self.groups.iter().find(|g| g.jobs.contains(&job))
    }
}

/// The airfield `denizens` make a template, if it has a stock.
fn airfield(denizens: &defs::DenizenComponent) -> Option<Airfield> {
    let stock: Vec<Id> = (denizens.inventory.iter())
        .filter_map(|i| Some(std::iter::repeat_n(i.actor_ids.clone()?, i.count as usize)))
        .flatten()
        .collect();
    if stock.is_empty() {
        return None;
    }
    let groups = (denizens.denizen_group.iter())
        .map(|g| {
            let [fewest, most] = g.size.unwrap_or([1.0, 1.0]).map(|n| n.max(0.0) as usize);
            AirGroup {
                templates: crate::supply::listed(g.actor_ids.as_deref()),
                fewest,
                most: most.max(fewest),
                jobs: (g.behavior.iter())
                    .flat_map(|b| b.split('+'))
                    .filter_map(AirJob::parse)
                    .collect(),
                formation: (g.formation_positions.iter())
                    .filter_map(|p| p.offset)
                    .collect(),
            }
        })
        .collect();
    let runway = denizens.runway.as_ref().map_or_else(Runway::default, |r| {
        let [x, y, z] = r.offset.unwrap_or([0.0; 3]);
        // Planes wait at the runway's start where it sets no hangar.
        let [hx, hy, hz] = r.hangar_offset.unwrap_or([x, y, z]);
        let point = |p: Option<[f32; 3]>| p.unwrap_or([0.0; 3]);
        // Lengths and delay the runway leaves out take the schema's defaults.
        Runway {
            offset: [x, y],
            height: z,
            orientation: unit(r.orientation),
            length: r.length.unwrap_or(4.0),
            hangar_offset: [hx, hy],
            hangar_height: hz,
            hangar_orientation: unit(r.hangar_orientation.or(r.orientation)),
            hangar_length: r.hangar_length.unwrap_or(0.0),
            delay: r.delay.unwrap_or(0.5),
            landing: r.has_landing_runway.unwrap_or(false).then(|| {
                let [x, y, z] = point(r.landing_offset);
                let [hx, hy, hz] = point(r.landing_hangar_offset);
                Landing {
                    offset: [x, y],
                    height: z,
                    orientation: unit(r.landing_orientation),
                    length: r.landing_length.unwrap_or(0.0),
                    hangar_offset: [hx, hy],
                    hangar_height: hz,
                    hangar_orientation: unit(r.landing_hangar_orientation),
                    hangar_length: r.landing_hangar_length.unwrap_or(0.0),
                }
            }),
        }
    });
    let cost = |c: &Option<defs::Resources>| {
        (c.iter())
            .flat_map(|c| c.amounts())
            .map(|(id, amount)| (id.clone(), amount))
            .collect()
    };
    Some(Airfield {
        stock,
        groups,
        runway,
        attack_cost: cost(&denizens.air_attack_cost),
        recon_cost: cost(&denizens.air_recon_cost),
        // The schema's default.
        guard_range: denizens.guard_range.unwrap_or(10.0),
        guard_operational_range: denizens.guard_operational_range.unwrap_or(0.0),
    })
}

/// How a template flies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aircraft {
    /// How far above the ground it flies.
    pub height: f32,
    /// How far above the ground it sits when down.
    pub taxi_height: f32,
    /// How fast it moves on the ground.
    pub taxi_speed: f32,
    /// What it's drawn at, of its size, on the ground.
    pub taxi_scale: f32,
    /// The radius of the circle it turns in.
    pub turn_radius: f32,
}

impl GameData {
    /// Every template with a stock of aircraft, by template id.
    pub fn airfields(&self) -> HashMap<Id, Airfield> {
        self.by_template(|t| airfield(t.denizen_component.as_ref()?))
    }

    /// How each template that flies flies, by template id.
    pub fn aircraft(&self) -> HashMap<Id, Aircraft> {
        self.by_template(|t| {
            let a = t.aircraft_component.as_ref()?;
            Some(Aircraft {
                height: a.operational_height?,
                taxi_height: a.taxi_height.unwrap_or(0.0),
                taxi_speed: a.taxi_speed.unwrap_or(1.0),
                taxi_scale: a.taxi_scale.unwrap_or(1.0),
                turn_radius: (t.mover_component.as_ref())
                    .and_then(|m| m.turn_radius)
                    .unwrap_or(0.0),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn denizens(text: &str) -> defs::DenizenComponent {
        let parsed = tgi::parse(text);
        let templates = tgi::Templates::new([&parsed.root]);
        let block = parsed.root.blocks_of("DenizenComponent").next().unwrap();
        templates.deserialize(block).unwrap()
    }

    #[test]
    fn an_airfield_has_a_place_for_each_plane_and_its_groups_jobs() {
        let found = airfield(&denizens(
            "[DenizenComponent]\n{\n\
             \tguard_range = 30\n\tguard_operational_range = 48\n\
             \t[DenizenGroup]\n\t{\n\t\tactor_ids = bomber\n\t\tsize = 1,1\n\
             \t\tbehavior = AIR_OFFENSIVE\n\
             \t\t[FormationPositions]\n\t\toffset = -9,+15,-2\n\t}\n\
             \t[DenizenGroup]\n\t{\n\t\tactor_ids = fighter\n\t\tsize = 1,2\n\
             \t\tbehavior = AIR_DEFENSIVE + AIR_RECON\n\t}\n\
             \t[Inventory]\n\tactor_ids = bomber\n\tcount = 2\n\n\
             \t[Inventory]\n\tactor_ids = fighter\n\tcount = 4\n\n\
             \t[Runway]\n\t{\n\t\thangar_offset = 2.5, 1, -.75\n\t\thangar_orientation = 0, 1\n\
             \t\thangar_length = 2.45\n\t\toffset = 0, 5, -.75\n\t\torientation = -1 ,0\n\
             \t\tlength = 4.8\n\
             \t\tdelay = 1\n\t}\n\
             \t[AirAttackCost]\n\tmoney = 100\n\
             \t[AirReconCost]\n\tmoney = 25\n}\n",
        ))
        .expect("an airfield");
        let stock: Vec<_> = found.stock.iter().map(Id::as_str).collect();
        assert_eq!(
            stock,
            [
                "bomber", "bomber", "fighter", "fighter", "fighter", "fighter"
            ]
        );
        let attack = found.group(AirJob::Offensive).expect("an attack group");
        assert_eq!(attack.templates, [Id::from("bomber")]);
        assert_eq!((attack.fewest, attack.most), (1, 1));
        assert_eq!(attack.formation, [[-9.0, 15.0, -2.0]]);
        let recon = found.group(AirJob::Recon).expect("a recon group");
        assert_eq!(recon.jobs, [AirJob::Defensive, AirJob::Recon]);
        assert_eq!((recon.fewest, recon.most), (1, 2));
        assert!(found.group(AirJob::Escort).is_none());
        assert_eq!(found.runway.offset, [0.0, 5.0]);
        assert_eq!(
            (found.runway.height, found.runway.hangar_height),
            (-0.75, -0.75)
        );
        assert_eq!(found.runway.orientation, [-1.0, 0.0]);
        assert_eq!(found.runway.delay, 1.0);
        assert_eq!(found.runway.length, 4.8);
        assert_eq!(found.runway.hangar_offset, [2.5, 1.0]);
        assert_eq!(found.runway.hangar_orientation, [0.0, 1.0]);
        assert_eq!(found.runway.hangar_length, 2.45);
        assert_eq!(found.attack_cost.get(&Id::from("money")), Some(&100.0));
        assert_eq!(found.recon_cost.get(&Id::from("money")), Some(&25.0));
        assert_eq!(
            (found.guard_range, found.guard_operational_range),
            (30.0, 48.0)
        );
    }

    #[test]
    fn a_carriers_runway_has_a_way_of_its_own_to_land_along() {
        let found = airfield(&denizens(
            "[DenizenComponent]\n{\n\
             \t[Inventory]\n\tactor_ids = fighter\n\tcount = 6\n\n\
             \t[Runway]\n\t{\n\t\thangar_offset = -0.5, -10, 1.5\n\
             \t\thangar_orientation = 0, 1\n\t\thangar_length = 10\n\
             \t\toffset = -0.5, 0, 1.5\n\t\torientation = 0, 1\n\t\tlength = 10\n\
             \t\thas_landing_runway = true\n\
             \t\tlanding_offset = -0.5, -10, 1.5\n\t\tlanding_orientation = 0, 1\n\
             \t\tlanding_length = 10\n\
             \t\tlanding_hangar_offset = -0.5, 0, 1.5\n\
             \t\tlanding_hangar_orientation = 0, 1\n\t\tlanding_hangar_length = 10\n\
             \t\tdelay = 1\n\t}\n}\n",
        ))
        .expect("an airfield");
        let landing = found.runway.landing.expect("a landing runway");
        assert_eq!((landing.offset, landing.height), ([-0.5, -10.0], 1.5));
        assert_eq!(landing.hangar_height, 1.5);
        assert_eq!(
            (found.runway.height, found.runway.hangar_height),
            (1.5, 1.5)
        );
        assert_eq!(landing.orientation, [0.0, 1.0]);
        assert_eq!(landing.length, 10.0);
        assert_eq!(landing.hangar_offset, [-0.5, 0.0]);
        assert_eq!(landing.hangar_orientation, [0.0, 1.0]);
        assert_eq!(landing.hangar_length, 10.0);
        let field = airfield(&denizens(
            "[DenizenComponent]\n{\n\t[Inventory]\n\tactor_ids = bomber\n\tcount = 2\n}\n",
        ))
        .expect("an airfield");
        assert_eq!(field.runway.landing, None);
    }

    #[test]
    fn what_has_no_stock_is_no_airfield() {
        let found = airfield(&denizens("[DenizenComponent]\n{\n\tguard_range = 30\n}\n"));
        assert_eq!(found, None);
    }

    #[test]
    fn what_a_runway_or_guard_leaves_out_takes_the_schemas_defaults() {
        let found = airfield(&denizens(
            "[DenizenComponent]\n{\n\t[Inventory]\n\tactor_ids = fighter\n\tcount = 1\n\n\
             \t[Runway]\n\t{\n\t\toffset = 0, 5, 0\n\t}\n}\n",
        ))
        .expect("an airfield");
        assert_eq!((found.runway.length, found.runway.delay), (4.0, 0.5));
        assert_eq!(
            (found.guard_range, found.guard_operational_range),
            (10.0, 0.0)
        );
    }
}
