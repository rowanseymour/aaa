//! Generates a random map and writes it as a picture: each tile its
//! terrain's colour, shaded by height, with scenery dark, actors red and
//! start locations white. For looking at the generator's output while
//! it's worked on.
//!
//! usage: random_map <game dir> <setup id> <size> <seed> <sides> <out.ppm>

use std::collections::HashMap;
use std::io::Write;

use tgdata::GameData;
use tgmap::generator::{self, Choices, Inputs, Settings, Side};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, id, size, seed, sides, out] = &args[..] else {
        return Err(
            "usage: random_map <game dir> <setup id> <size> <seed> <sides> <out.ppm>".into(),
        );
    };
    let sides: usize = sides.parse()?;
    let game = GameData::open(dir.as_ref())?;
    let setups = game.random_map_setups();
    let setup = (setups.iter())
        .find(|s| s.id.as_str().eq_ignore_ascii_case(id))
        .ok_or("no such setup")?;
    let size: f32 = size.parse()?;
    // Every slider at the middle of its range, as the dialog first has it.
    let values: Vec<f32> = (setup.brushes.iter())
        .map(|b| (b.range[0] + b.range[1]) / 2.0)
        .collect();
    let inputs = Inputs::new(&game, &setups);
    let majors = setup.kingdoms.iter().filter(|k| !k.independent).take(sides);
    let independents = setup.kingdoms.iter().filter(|k| k.independent);
    let mut in_match: Vec<_> = majors.chain(independents).collect();
    in_match.sort_by_key(|k| setup.kingdoms.iter().position(|o| o.id == k.id));
    let sides: Vec<Side> = (in_match.into_iter())
        .map(|k| Side {
            id: k.id.clone(),
            team: k.team.clone(),
        })
        .collect();
    let choices: Vec<Choices> = (setup.kingdoms.iter())
        .map(|k| Choices {
            colour: k.colour.clone(),
            nation: k.nation.clone(),
            general: k.faction.clone(),
        })
        .collect();
    let settings = Settings {
        setup,
        sides: &sides,
        values: &HashMap::new(),
        difficulty: None,
        choices: &choices,
    };
    let generated = generator::generate([size, size], &values, &settings, seed.parse()?, &inputs)?;
    let shaped = &generated.shaped;
    let land = &shaped.land;
    let mut marks = HashMap::new();
    for o in &generated.placement.objects {
        let actor = inputs.placing(&o.template).is_some_and(|p| p.actor);
        let (colour, reach) = match actor {
            true => ([220, 30, 30], 2),
            false => ([30, 40, 20], 0),
        };
        mark(&mut marks, land.cols, o.position, reach, colour);
    }
    for (_, at) in &generated.placement.starts {
        mark(&mut marks, land.cols, *at, 3, [255, 255, 255]);
    }
    let colours = game.terrain_variations();
    let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
    write!(file, "P6\n{} {}\n255\n", land.cols, land.rows)?;
    for j in (0..land.rows).rev() {
        for i in 0..land.cols {
            let tile = j * land.cols + i;
            let swatch = &land.swatches[land.tiles[tile] as usize];
            let colour = colours
                .get(&swatch.variation)
                .map_or([1.0, 0.0, 1.0], |v| v.color);
            let v = land.corners(tile)[0];
            let height = land.heights[v] + land.mountain[v];
            let shade = (0.6 + height / 25.0).clamp(0.2, 1.4);
            let rgb = (marks.get(&tile).copied())
                .unwrap_or_else(|| colour.map(|c| ((c * shade).clamp(0.0, 1.0) * 255.0) as u8));
            file.write_all(&rgb)?;
        }
    }
    println!(
        "{}: {} swatches, sun {:?}, weather {:?}",
        setup.id,
        land.swatches.len(),
        shaped.sun,
        shaped.weather
    );
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for o in &generated.placement.objects {
        *counts
            .entry(o.group.as_ref().map_or("scenery", |g| g.as_str()))
            .or_default() += 1;
    }
    let shore: std::collections::HashSet<_> = (inputs.terrains.values())
        .filter_map(|t| t.shore_effect.clone())
        .collect();
    let along: Vec<_> = (generated.placement.objects.iter())
        .filter(|o| shore.contains(&o.template))
        .collect();
    println!("  shore effects: {}", along.len());
    if let Some(o) = along.get(along.len() / 2) {
        println!("  one: {} at {:?}", o.template, o.position);
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort();
    for (group, n) in counts {
        println!("  {group}: {n}");
    }
    for (side, at) in &generated.placement.starts {
        println!("  start {side} at {at:?}");
    }
    Ok(())
}

/// Colours the tiles within `reach` of `at`.
fn mark(
    marks: &mut HashMap<usize, [u8; 3]>,
    cols: usize,
    at: [f32; 2],
    reach: i64,
    colour: [u8; 3],
) {
    let tile = |c: f32| (c / 2.0).floor() as i64;
    for dj in -reach..=reach {
        for di in -reach..=reach {
            let (i, j) = (tile(at[0]) + di, tile(at[1]) + dj);
            if (0..cols as i64).contains(&i) && (0..cols as i64).contains(&j) {
                marks.insert(j as usize * cols + i as usize, colour);
            }
        }
    }
}
