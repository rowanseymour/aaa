//! The ground a building levels under itself as it arrives on the map.

use std::collections::HashMap;
use std::f32::consts::SQRT_2;

use tgck::map::CELL_SIZE;
use tgdata::Shape;

use crate::obstacle::Obstacle;

/// How far outside a levelled shape vertices are moved part way to its
/// level: one vertex diagonal.
const REACH: f32 = CELL_SIZE * SQRT_2;

/// A change too small to count.
const HAIR: f32 = 0.0001;

/// How the ground round levelled ground is eased.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Easing {
    /// The steepest it's left, in metres up per metre across, where its
    /// terrain has no slope of its own.
    pub slope: f32,
    /// The lowest and highest the ground can be.
    pub elevations: [f32; 2],
}

/// A height map of `side` vertices a side, and which of them are water's.
pub(crate) struct Grid<'a> {
    pub heights: &'a [f32],
    pub water: &'a [u8],
    pub side: usize,
}

impl Grid<'_> {
    /// The vertices levelling `footprint` to `level` moves, each with its
    /// new height, in the order they're first moved: those under and just
    /// round it, then the ground eased to meet them, as steep as
    /// `tile_slope` allows on a tile, by row-major index, that has a slope
    /// of its own. None where that would move a water vertex.
    pub(crate) fn levelled(
        &self,
        footprint: &Obstacle,
        level: f32,
        easing: Easing,
        tile_slope: impl Fn(usize) -> f32,
    ) -> Vec<(usize, f32)> {
        // Each moved vertex's height and the ring of easing it was moved in.
        let mut moved: HashMap<usize, (f32, u32)> = HashMap::new();
        let mut queue = Vec::new();
        for v in self.boxed(footprint) {
            let h = self.heights[v];
            let d = footprint.distance(self.position(v));
            let to = match d {
                0.0 => level,
                d if d <= REACH => h + (level - h) * (1.0 - d / REACH),
                _ => continue,
            };
            if (to - h).abs() > HAIR {
                moved.insert(v, (to, 0));
                queue.push(v);
            }
        }
        let tiles = self.side - 1;
        let mut next = 0;
        while let Some(&v) = queue.get(next) {
            next += 1;
            let (h, ring) = moved[&v];
            let [i, j] = [v % self.side, v / self.side].map(|c| c.min(tiles - 1));
            let slope = match tile_slope(j * tiles + i) {
                s if ring > 0 && s > 0.0 => s,
                _ => easing.slope,
            };
            for (n, d) in self.neighbours(v) {
                let now = match moved.get(&n) {
                    Some(&(_, r)) if r < ring => continue,
                    Some(&(at, _)) => at,
                    None => self.heights[n],
                };
                if (now - h).abs() <= slope * d + HAIR {
                    continue;
                }
                let pushed = h + (now - h).signum() * slope * d;
                match moved.get_mut(&n) {
                    Some(entry) => entry.0 = pushed,
                    None => {
                        moved.insert(n, (pushed, ring + 1));
                        queue.push(n);
                    }
                }
            }
        }
        let [low, high] = easing.elevations;
        let out: Vec<(usize, f32)> = (queue.into_iter())
            .map(|v| (v, moved[&v].0.clamp(low, high)))
            .collect();
        let wet = |&(v, h): &(usize, f32)| self.water[v] != 0 && (h - self.heights[v]).abs() > HAIR;
        match out.iter().any(wet) {
            true => Vec::new(),
            false => out,
        }
    }

    /// The vertices of the box round `footprint` its bounding radius makes,
    /// widened out to the grid.
    fn boxed(&self, footprint: &Obstacle) -> impl Iterator<Item = usize> + '_ {
        let radius = match footprint.shape {
            Shape::Point => 0.0,
            Shape::Circle { radius } => radius,
            Shape::Rect { width, height } => libm::hypotf(width, height) / 2.0,
        };
        let last = self.side as i64 - 1;
        let [x, y] = footprint.position;
        let from = |c: f32| (((c - radius) / CELL_SIZE).floor() as i64).clamp(0, last) as usize;
        let to = |c: f32| (((c + radius) / CELL_SIZE).ceil() as i64).clamp(0, last) as usize;
        let (xs, ys) = (from(x)..=to(x), from(y)..=to(y));
        let side = self.side;
        ys.flat_map(move |j| xs.clone().map(move |i| j * side + i))
    }

    /// Where vertex `v` lies, in world units.
    fn position(&self, v: usize) -> [f32; 2] {
        [v % self.side, v / self.side].map(|c| c as f32 * CELL_SIZE)
    }

    /// Vertex `v`'s eight neighbours on the map, round from its low
    /// corner, each with its distance.
    fn neighbours(&self, v: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        const AROUND: [(i64, i64); 8] = [
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
            (1, 0),
            (1, -1),
            (0, -1),
        ];
        let side = self.side as i64;
        let (i, j) = ((v % self.side) as i64, (v / self.side) as i64);
        AROUND.into_iter().filter_map(move |(di, dj)| {
            let (ni, nj) = (i + di, j + dj);
            if !(0..side).contains(&ni) || !(0..side).contains(&nj) {
                return None;
            }
            let d = match di != 0 && dj != 0 {
                true => CELL_SIZE * SQRT_2,
                false => CELL_SIZE,
            };
            Some(((nj * side + ni) as usize, d))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: usize = 21;
    const EASING: Easing = Easing {
        slope: 0.5,
        elevations: [-10.0, 14.0],
    };

    /// A 4 m square standing in the middle of the grid.
    fn square() -> Obstacle {
        let shape = Shape::Rect {
            width: 4.0,
            height: 4.0,
        };
        Obstacle::new([20.0, 20.0], [0.0, -1.0], shape)
    }

    fn levelled(heights: &[f32], water: &[u8], level: f32) -> Vec<f32> {
        let grid = Grid {
            heights,
            water,
            side: SIDE,
        };
        let mut out = heights.to_vec();
        for (v, h) in grid.levelled(&square(), level, EASING, |_| 0.0) {
            out[v] = h;
        }
        out
    }

    #[test]
    fn a_building_levels_under_it_and_eases_the_ground_round_it() {
        let flat = vec![0.0; SIDE * SIDE];
        let after = levelled(&flat, &[0; SIDE * SIDE], 2.0);
        // From x and y 16 to 24 m: the edges taken first are lowered by
        // their part-moved neighbours outside, the others raise theirs.
        let expected = [
            [0.17, 0.59, 0.59, 0.59, 0.17],
            [0.59, 1.59, 1.59, 1.59, 0.59],
            [0.59, 1.59, 2.00, 2.00, 1.00],
            [0.59, 1.59, 2.00, 2.00, 1.00],
            [0.17, 0.59, 1.00, 1.00, 0.59],
        ];
        for (row, heights) in expected.iter().enumerate() {
            for (column, &h) in heights.iter().enumerate() {
                let at = after[(8 + row) * SIDE + 8 + column];
                assert!((at - h).abs() < 0.005, "({column}, {row}): {at}");
            }
        }
        // Beyond, untouched.
        let moved = after.iter().filter(|&&h| h != 0.0).count();
        assert_eq!(moved, 25);
    }

    #[test]
    fn ground_already_level_is_left_alone() {
        let flat = vec![1.0; SIDE * SIDE];
        let grid = Grid {
            heights: &flat,
            water: &[0; SIDE * SIDE],
            side: SIDE,
        };
        assert!(grid.levelled(&square(), 1.0, EASING, |_| 0.0).is_empty());
    }

    #[test]
    fn a_building_whose_levelling_reaches_water_levels_nothing() {
        let flat = vec![0.0; SIDE * SIDE];
        let mut water = vec![0; SIDE * SIDE];
        // Within the eased skirt.
        water[10 * SIDE + 12] = 1;
        assert_eq!(levelled(&flat, &water, 2.0), flat);
        // A water vertex the easing doesn't reach doesn't stop it.
        water[10 * SIDE + 12] = 0;
        water[0] = 1;
        assert_eq!(levelled(&flat, &water, 2.0)[10 * SIDE + 10], 2.0);
    }

    #[test]
    fn a_terrain_with_a_slope_of_its_own_eases_by_it_past_the_first_ring() {
        let flat = vec![0.0; SIDE * SIDE];
        let grid = Grid {
            heights: &flat,
            water: &[0; SIDE * SIDE],
            side: SIDE,
        };
        let gentle = grid.levelled(&square(), 4.0, EASING, |_| 0.0);
        let steep = grid.levelled(&square(), 4.0, EASING, |_| 2.0);
        assert!(steep.len() < gentle.len());
    }
}
