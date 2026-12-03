//! How painting mountains and water shapes the mountain height map, the
//! slopes it's eased to, and the water areas the height map holds still.

use std::collections::{HashMap, HashSet};

use tgdata::{PaintedTerrain, TerrainKind};

use super::land::{AROUND, Land, TILE, len};

/// The most water areas a map holds.
const MOST_WATER_AREAS: u8 = 254;
/// How near a water area's level another area's water must be to join it.
const WATER_LEVEL_TOLERANCE: f32 = 0.1;

/// What a slider's blobs have set vertices of the mountain height map to,
/// before they're eased and laid.
#[derive(Debug, Default)]
pub struct Pending {
    values: HashMap<usize, f32>,
    /// The vertices in the order they were first set.
    order: Vec<usize>,
}

impl Pending {
    fn set(&mut self, vertex: usize, value: f32) {
        if self.values.insert(vertex, value).is_none() {
            self.order.push(vertex);
        }
    }
}

/// Sets the corners of a mountain or water blob's `tiles` towards `peak`
/// above their height so far, or above nothing where `opposite` says the
/// tile was the other of water and mountain.
pub fn blob(
    land: &Land,
    pending: &mut Pending,
    tiles: &[usize],
    peak: f32,
    opposite: impl Fn(usize) -> bool,
    [low, high]: [f32; 2],
) {
    let mut weights: HashMap<usize, f32> = HashMap::new();
    let mut targets: HashMap<usize, f32> = HashMap::new();
    let mut order = Vec::new();
    for &tile in tiles {
        let zeroed = opposite(tile);
        for vertex in land.corners(tile) {
            let base = match zeroed {
                true => 0.0,
                false => (pending.values.get(&vertex).copied()).unwrap_or(land.mountain[vertex]),
            };
            targets.insert(vertex, (base + peak).clamp(low, high));
            let weight = weights.entry(vertex).or_insert_with(|| {
                order.push(vertex);
                0.0
            });
            *weight += 0.25;
        }
    }
    for vertex in order {
        pending.set(vertex, weights[&vertex] * targets[&vertex]);
    }
}

/// Lays a slider's blobs' values on the mountain height map, eased from
/// the outside in to no steeper than `slope`.
pub fn ease(land: &mut Land, pending: Pending, slope: f32) {
    let set: HashSet<usize> = pending.order.iter().copied().collect();
    let mut settled: HashSet<usize> = HashSet::new();
    let outside = |v: usize, land: &Land| neighbours(land, v).any(|(n, _)| !set.contains(&n));
    let mut ring: Vec<usize> = (pending.order.iter().copied())
        .filter(|&v| outside(v, land))
        .collect();
    let mut against: HashSet<usize> = HashSet::new();
    let mut first = true;
    while !ring.is_empty() {
        for &v in &ring {
            let value = pending.values[&v];
            let asks: Vec<f32> = neighbours(land, v)
                .filter(|(n, _)| match first {
                    true => !set.contains(n),
                    false => against.contains(n),
                })
                .filter_map(|(n, d)| {
                    let h = land.mountain[n];
                    ((h - value).abs() / d > slope + 0.0001)
                        .then(|| h - (h - value).signum() * d * slope)
                })
                .collect();
            land.mountain[v] = match asks.is_empty() {
                true => value,
                false => asks.iter().sum::<f32>() / asks.len() as f32,
            };
            settled.insert(v);
        }
        against = ring.iter().copied().collect();
        first = false;
        ring = (pending.order.iter().copied())
            .filter(|v| !settled.contains(v))
            .filter(|&v| neighbours(land, v).any(|(n, _)| against.contains(&n)))
            .collect();
    }
    for v in pending.order {
        if !settled.contains(&v) {
            land.mountain[v] = pending.values[&v];
        }
    }
}

/// A vertex's neighbours on the grid, in order, each with its distance.
fn neighbours(land: &Land, vertex: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
    let (i, j) = land.vertex_at(vertex);
    AROUND.iter().filter_map(move |&(di, dj)| {
        let d = if di != 0 && dj != 0 {
            TILE * std::f32::consts::SQRT_2
        } else {
            TILE
        };
        Some((land.vertex(i + di, j + dj)?, d))
    })
}

/// The vertices a stroke has given heights, and what each was before it.
#[derive(Debug, Default)]
pub struct Ridge {
    vertices: Vec<usize>,
    before: HashMap<usize, f32>,
}

impl Ridge {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }
}

/// Gives the vertices along one streak of a stroke its `peak` on the
/// mountain height map, adding them to the stroke's `ridge`.
pub fn streak_points(
    land: &mut Land,
    from: [f32; 2],
    to: [f32; 2],
    peak: f32,
    terrain: &PaintedTerrain,
    [low, high]: [f32; 2],
    ridge: &mut Ridge,
) {
    let length = len(to[0] - from[0], to[1] - from[1]);
    let mut points = Vec::new();
    let mut along = 0.0;
    while along < length {
        let t = along / length;
        points.push([
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
        ]);
        along += TILE;
    }
    points.push(to);
    let water = terrain.kind == TerrainKind::Water;
    for [x, y] in points {
        let nearest = |c: f32| ((c.trunc() + 1.0) / TILE).floor() as i64;
        let Some(v) = land.vertex(nearest(x), nearest(y)) else {
            continue;
        };
        let was = *ridge.before.entry(v).or_insert_with(|| {
            ridge.vertices.push(v);
            land.mountain[v]
        });
        let mut h = if water { was.min(peak) } else { was.max(peak) };
        h = h.clamp(low, high);
        if water {
            h = h.max(-terrain.max_depth);
        }
        land.mountain[v] = h;
    }
}

/// Has a streak's ridge vertices push their neighbours on the mountain
/// height map to no steeper than `slope`.
pub fn spread(land: &mut Land, ridge: &Ridge, slope: f32, [low, high]: [f32; 2]) {
    let seeds = ridge
        .vertices
        .iter()
        .map(|&v| (v, land.mountain[v]))
        .collect();
    let moved = push_out(land, &land.mountain, seeds, |_| slope);
    for (v, h) in moved {
        land.mountain[v] = h.clamp(low, high);
    }
}

/// Pushes the neighbours of `seeds` (vertices at new heights, over
/// `heights`) until no slope is steeper than `slope_of` a vertex allows;
/// every vertex moved with its new height, in the order first moved.
pub fn push_out(
    land: &Land,
    heights: &[f32],
    seeds: Vec<(usize, f32)>,
    slope_of: impl Fn(usize) -> f32,
) -> Vec<(usize, f32)> {
    // Each moved vertex's height and how many steps it is from a seed.
    let mut moved: HashMap<usize, (f32, u32)> = HashMap::new();
    let mut queue = Vec::new();
    for (v, h) in seeds {
        if moved.insert(v, (h, 0)).is_none() {
            queue.push(v);
        }
    }
    let mut next = 0;
    while let Some(&v) = queue.get(next) {
        next += 1;
        let (h, steps) = moved[&v];
        let slope = slope_of(v);
        for (n, d) in neighbours(land, v) {
            let now = match moved.get(&n) {
                Some(&(_, s)) if s <= steps => continue,
                Some(&(at, _)) => at,
                None => heights[n],
            };
            if (now - h).abs() / d <= slope + 0.0001 {
                continue;
            }
            let pushed = h + (now - h).signum() * d * slope;
            match moved.get_mut(&n) {
                Some(entry) => entry.0 = pushed,
                None => {
                    moved.insert(n, (pushed, steps + 1));
                    queue.push(n);
                }
            }
        }
    }
    queue.into_iter().map(|v| (v, moved[&v].0)).collect()
}

/// The fill a water blob that painted `grown` starts its water area from,
/// and the area's number: the first of its tiles already in an area, and
/// that area, else its last tile and the lowest number no area uses. None
/// when every number is in use.
pub fn water_area(land: &Land, grown: &[usize]) -> Option<(usize, u8)> {
    if let Some(&tile) = grown.iter().find(|&&t| land.water[t] != 0) {
        return Some((tile, land.water[tile]));
    }
    let last = *grown.last()?;
    let mut used = [false; 256];
    for &area in &land.water {
        used[area as usize] = true;
    }
    (1..=MOST_WATER_AREAS)
        .find(|&n| !used[n as usize])
        .map(|n| (last, n))
}

/// Runs a water slider's fills in order, each taking the water tiles
/// connected to its start eight ways, other areas' among them where their
/// height is near its level; then holds their corners.
pub fn fill_water_areas(land: &mut Land, fills: &[(usize, u8)]) {
    let centre_height = |land: &Land, tile: usize| {
        land.corners(tile)
            .iter()
            .map(|&v| land.heights[v])
            .sum::<f32>()
            / 4.0
    };
    for &(start, area) in fills {
        let level = centre_height(land, start);
        let mut seen = vec![false; land.tiles.len()];
        seen[start] = true;
        let mut stack = vec![start];
        while let Some(tile) = stack.pop() {
            land.water[tile] = area;
            for v in land.corners(tile) {
                land.held[v] = true;
            }
            let (i, j) = ((tile % land.cols) as i64, (tile / land.cols) as i64);
            for (di, dj) in AROUND {
                let Some(near) = land.tile(i + di, j + dj).filter(|&t| !seen[t]) else {
                    continue;
                };
                let joins = land.kind(near) == TerrainKind::Water
                    && (land.water[near] == 0
                        || land.water[near] == area
                        || (centre_height(land, near) - level).abs() <= WATER_LEVEL_TOLERANCE);
                if joins {
                    seen[near] = true;
                    stack.push(near);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::land::Swatch;
    use tgdata::Id;

    fn land(size: f32) -> Land {
        let ground = Swatch {
            variation: Id::from("grass01"),
            terrain: Id::from("grass"),
            kind: TerrainKind::Land,
        };
        Land::new([size, size], ground, 2.0)
    }

    #[test]
    fn a_mountain_blob_peaks_inside_and_quarters_at_its_edge() {
        let land = land(16.0);
        let mut pending = Pending::default();
        let middle = land.tile(3, 3).unwrap();
        let corner = land.tile(0, 0).unwrap();
        // 0.85 × 20 = 17, held to the highest the ground goes, 14.
        blob(
            &land,
            &mut pending,
            &[middle, corner],
            17.0,
            |_| false,
            [-10.0, 14.0],
        );
        let edge = land.corners(corner)[0];
        assert_eq!(pending.values[&edge], 3.5);
    }

    #[test]
    fn easing_pulls_a_lone_peak_down_to_the_slope() {
        let mut land = land(16.0);
        let mut pending = Pending::default();
        let middle = land.vertex(4, 4).unwrap();
        pending.set(middle, 10.0);
        ease(&mut land, pending, 1.0);
        // Every neighbour is at 0 and asks for 0 + d × 1: four at 2 and
        // four at 2√2.
        let expected = (4.0 * 2.0 + 4.0 * 2.0 * std::f32::consts::SQRT_2) / 8.0;
        assert!((land.mountain[middle] - expected).abs() < 1e-5);
    }

    #[test]
    fn pushing_out_holds_slopes_to_the_limit() {
        let land = land(32.0);
        let middle = land.vertex(8, 8).unwrap();
        let moved = push_out(&land, &land.heights, vec![(middle, 12.0)], |_| 1.0);
        let heights: HashMap<usize, f32> = moved.into_iter().collect();
        let next = land.vertex(9, 8).unwrap();
        assert_eq!(heights[&next], 10.0);
        // Ten metres above the ground at a metre a metre reaches no further
        // than five vertices out.
        let far = land.vertex(14, 8).unwrap();
        assert!(!heights.contains_key(&far));
    }

    #[test]
    fn water_areas_fill_eight_ways_and_take_over_what_they_touch() {
        let mut land = land(16.0);
        let water = Swatch {
            variation: Id::from("ocean01"),
            terrain: Id::from("ocean"),
            kind: TerrainKind::Water,
        };
        land.swatches.push(water);
        let pool = [land.tile(1, 1).unwrap(), land.tile(2, 2).unwrap()];
        let lake = land.tile(6, 6).unwrap();
        for t in pool.into_iter().chain([lake]) {
            land.tiles[t] = 1;
        }
        let first = water_area(&land, &[lake]).unwrap();
        fill_water_areas(&mut land, &[first]);
        assert_eq!(land.water[lake], 1);
        // A new blob takes the lowest number free, and diagonal tiles join.
        let second = water_area(&land, &[pool[0]]).unwrap();
        assert_eq!(second, (pool[0], 2));
        fill_water_areas(&mut land, &[second]);
        assert_eq!(land.water[pool[1]], 2);
        // A blob touching an area keeps that area's number.
        assert_eq!(water_area(&land, &[pool[1], lake]), Some((pool[1], 2)));
        let corner = land.corners(lake)[3];
        assert!(land.held[corner]);
        // Nothing writes the surface into the height map.
        assert_eq!(land.heights[corner], 2.0);
    }
}
