//! Generating a random map from one of the game's random map setups, as
//! the random maps spec describes: the same setup, settings and seed make
//! the same map on every machine.

mod balance;
mod choices;
mod heap;
mod heights;
mod land;
mod noise;
mod numbers;
mod paint;
mod placement;
mod scenery;
mod shares;
mod shore;

pub use choices::{Choices, Drawable, Pool};
pub use land::{Land, Swatch};
pub use numbers::Numbers;
pub(crate) use placement::{pick, pick_aspect};
pub use placement::{Failure, Object, Placement, Settings, Side, place, terrain};

use std::collections::HashMap;
use std::sync::Arc;

use tgdata::{
    Body, DIFFICULTY_LEVEL, GameData, Id, PaintedTerrain, Placing, RandomMapRules, RandomMapSetup,
    RuleKind, TerrainKind, Variation,
};

/// What the generator reads of the game's data.
pub struct Inputs {
    pub terrains: HashMap<Id, PaintedTerrain>,
    /// What every tile holds before painting: the first variation of the
    /// first terrain the setup's biome lists, by setup.
    pub grounds: HashMap<Id, Swatch>,
    pub rules: RandomMapRules,
    pub variations: Arc<HashMap<Id, Variation>>,
    pub bodies: HashMap<Id, Body>,
    /// What placing each template needs, in the order they're defined.
    pub placings: Vec<(Id, Placing)>,
    placing_index: HashMap<Id, usize>,
    /// The match's difficulty levels, easiest first.
    pub difficulty_levels: Vec<Id>,
    /// Every biome with its terrains, in load order.
    pub biomes: Vec<(Id, Vec<Id>)>,
    /// How far a building's footprint reaches beyond its blocking shape.
    pub padding: f32,
    /// What sides' open choices are drawn from.
    pub pool: Pool,
}

impl Inputs {
    pub fn new(game: &GameData, setups: &[RandomMapSetup]) -> Inputs {
        let terrains = (*game.painted_terrains()).clone();
        let grounds = (setups.iter())
            .filter_map(|s| {
                let terrain = game.biome_terrains(s.biome.as_ref()?).into_iter().next()?;
                let painted = terrains.get(&terrain)?;
                let (variation, _) = painted.variations.first()?;
                let swatch = Swatch {
                    variation: variation.clone(),
                    terrain,
                    kind: painted.kind,
                };
                Some((s.id.clone(), swatch))
            })
            .collect();
        let placings = game.placings();
        let placing_index = (placings.iter().enumerate())
            .map(|(i, (id, _))| (id.clone(), i))
            .collect();
        let rules = game.lobby_rules();
        let levels = rules
            .into_iter()
            .find(|r| r.id.as_str() == DIFFICULTY_LEVEL);
        let difficulty_levels = match levels.map(|r| r.kind) {
            Some(RuleKind::Choice(choices)) => choices.into_iter().map(|c| c.id).collect(),
            _ => Vec::new(),
        };
        Inputs {
            terrains,
            grounds,
            rules: game.random_map_rules(),
            variations: game.terrain_variations(),
            bodies: game.bodies(),
            placings,
            placing_index,
            difficulty_levels,
            biomes: game.biomes(),
            padding: game.building_padding().unwrap_or(2.0),
            pool: Pool {
                colours: game.kingdom_color_order(),
                nations: (game.nations_in_load_order().into_iter())
                    .map(|n| Drawable {
                        id: n.id,
                        selectable: n.selectable,
                        generals: n.factions.into_iter().map(|f| (f.id, f.public)).collect(),
                    })
                    .collect(),
            },
        }
    }

    pub fn placing(&self, template: &Id) -> Option<&Placing> {
        let i = *self.placing_index.get(template)?;
        Some(&self.placings[i].1)
    }
}

/// The ground of a random map before anything is placed on it, with the
/// sun and weather picked for it, by id.
pub struct Shaped {
    pub land: Land,
    pub sun: Option<Id>,
    pub weather: Option<Id>,
}

/// Shapes the ground of a map of `setup` at `size` metres, its terrain
/// sliders at `values`, from `numbers` as the sides' choices have left
/// them: the sun and weather picked, the terrain painted and the height
/// noise applied.
pub fn shape(
    setup: &RandomMapSetup,
    size: [f32; 2],
    values: &[f32],
    numbers: &mut Numbers,
    inputs: &Inputs,
) -> Result<Shaped, String> {
    if values.len() != setup.brushes.len() {
        return Err(format!(
            "{} terrain values for {}'s {} terrain sliders",
            values.len(),
            setup.id,
            setup.brushes.len()
        ));
    }
    let ground = (inputs.grounds.get(&setup.id).cloned())
        .ok_or_else(|| format!("{}: no ground for its biome", setup.id))?;
    let rules = &inputs.rules;
    let mut picked = |list: &[Id]| match list.len() {
        0 => None,
        n => Some(list[numbers.pick(n)].clone()),
    };
    let sun = picked(&setup.suns);
    let weather = picked(&setup.weathers).filter(|w| !w.as_str().eq_ignore_ascii_case("NONE"));
    let mut land = Land::new(size, ground, rules.ground);
    let caps = [
        setup.max_water.unwrap_or(rules.max_water),
        setup.max_mountain.unwrap_or(rules.max_mountain),
    ];
    paint::paint(
        &mut land,
        numbers,
        (&setup.brushes, values),
        &inputs.terrains,
        caps,
        rules,
    );
    let slopes: Vec<f32> = (land.swatches.iter())
        .map(|s| match s.kind {
            TerrainKind::Land => 0.0,
            _ => inputs.terrains.get(&s.terrain).map_or(0.0, |t| t.max_slope),
        })
        .collect();
    for noise in &setup.noise {
        noise::apply(&mut land, numbers, noise, &slopes, rules.elevation);
    }
    Ok(Shaped { land, sun, weather })
}

/// A generated map: its ground, what stands on it and its sides' start
/// locations, with the choices drawn for its sides.
pub struct Generated {
    /// Each of the setup's sides', in its order.
    pub choices: Vec<Choices>,
    pub shaped: Shaped,
    pub placement: Placement,
    /// Where the random numbers stand once it's made, for match start to
    /// carry on from.
    pub numbers: Numbers,
}

/// Generates a map of `settings.setup` at `size` metres from `seed`, its
/// terrain sliders at `values`, trying afresh from where the random
/// numbers got to as often as the rules allow.
pub fn generate(
    size: [f32; 2],
    values: &[f32],
    settings: &Settings,
    seed: u32,
    inputs: &Inputs,
) -> Result<Generated, String> {
    let mut numbers = Numbers::seeded(seed);
    let mut failed = String::from("no attempts");
    for _ in 0..inputs.rules.tries.max(1) {
        let mut choices = settings.choices.to_vec();
        choices.resize(settings.setup.kingdoms.len(), Choices::default());
        choices::draw(&mut choices, &inputs.pool, &mut numbers);
        let mut shaped = shape(settings.setup, size, values, &mut numbers, inputs)?;
        match place(&mut shaped.land, settings, &mut numbers, inputs) {
            Ok(placement) => {
                return Ok(Generated {
                    choices,
                    shaped,
                    placement,
                    numbers,
                });
            }
            Err(Failure::Try(why) | Failure::Attempt(why)) => failed = why,
        }
        numbers = Numbers::seeded(numbers.state());
    }
    Err(format!("random map creation failed: {failed}"))
}

/// The height map and mountain height map of `land`, the water's vertices
/// marked in the first.
pub fn height_maps(land: &Land, rules: &RandomMapRules) -> [tgck::map::HeightMap; 2] {
    let side = land.cols + 1;
    let height_map = |heights: &[f32], layer: Vec<u8>| tgck::map::HeightMap {
        version: 1,
        min: rules.elevation[0],
        max: rules.elevation[1],
        default: rules.ground,
        resolution_bits: tgck::map::RESOLUTION_BITS,
        side,
        heights: heights.to_vec(),
        layer,
    };
    let water = land.held.iter().map(|&h| u8::from(h)).collect();
    [
        height_map(&land.heights, water),
        height_map(&land.mountain, vec![0; side * side]),
    ]
}

/// The ground of `land`, as a match has it.
fn ground(land: &Land, inputs: &Inputs) -> Result<crate::Ground, String> {
    let [heights, mountain] = height_maps(land, &inputs.rules);
    crate::Ground::new(&heights, &mountain, &terrain(land), &inputs.variations)
}
