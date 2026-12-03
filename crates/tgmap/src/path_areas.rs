//! The areas moves too far to plan over tiles at once go by: a map's
//! [regions](crate::Regions), a move going from area to area along a chain
//! of joined ones of the kind it starts in.

use std::collections::BinaryHeap;

use crate::nearest::{Nearest, distance};
use crate::regions::NONE;
use crate::tile::Tile;
use crate::{RegionKind, Regions};

/// The most areas a chain takes in, the one it starts in included.
pub const MOST_AREAS: usize = 254;

/// One area: a region.
#[derive(Debug, Clone, PartialEq)]
pub struct PathArea {
    /// Its kind of ground: a chain keeps to the kind it starts in.
    pub kind: RegionKind,
    /// The region's centre.
    pub centre: [f32; 2],
    /// How many tiles it has.
    pub tiles: u32,
    /// The areas sharing a tile edge with it, of any kind.
    pub borders: Vec<u32>,
}

/// A map's areas, and which tile is in which.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PathAreas {
    pub areas: Vec<PathArea>,
    side: usize,
    /// Row-major, each tile's area, or none.
    tiles: Vec<u32>,
}

/// A chain of joined areas, the one it starts in first.
#[derive(Debug, Clone, PartialEq)]
pub struct Chain {
    pub areas: Vec<u32>,
    /// Whether it was cut short of where it was going, at the area reached
    /// nearest there.
    pub cut: bool,
}

impl PathAreas {
    /// The areas `regions` make.
    pub fn of(regions: &Regions) -> PathAreas {
        let mut sizes = vec![0u32; regions.regions.len()];
        for &r in regions.tiles.iter().filter(|&&r| r != NONE) {
            sizes[r as usize] += 1;
        }
        let areas = (regions.regions.iter().enumerate())
            .map(|(r, region)| PathArea {
                kind: regions.kind(r),
                centre: region.centre,
                tiles: sizes[r],
                borders: region.neighbours.iter().map(|&(n, _)| n as u32).collect(),
            })
            .collect();
        PathAreas {
            areas,
            side: regions.side,
            tiles: regions.tiles.clone(),
        }
    }

    /// The area the tile under `at` is in, if it's on the map and in one.
    pub fn at(&self, at: [f32; 2]) -> Option<u32> {
        let i = Tile::at(at).index(self.side)?;
        self.tiles.get(i).copied().filter(|&a| a != NONE)
    }

    /// Whether `at` is in area `a` or one sharing a tile edge with it.
    pub fn in_or_beside(&self, a: u32, at: [f32; 2]) -> bool {
        let Some(here) = self.at(at) else {
            return false;
        };
        here == a || self.areas[a as usize].borders.contains(&here)
    }

    /// The chain of areas, each joined to the next and all of the kind
    /// of the one `from` is in, from that one to the one `to` is in,
    /// nearest first by the way between their centres. One longer than
    /// [`MOST_AREAS`] is cut at the area reached nearest `to`. None where
    /// no chain joins them.
    pub fn chain(&self, from: [f32; 2], to: [f32; 2]) -> Option<Chain> {
        let (start, goal) = (self.at(from)?, self.at(to)?);
        let kind = self.areas[start as usize].kind;
        let crosses = |a: u32| self.areas[a as usize].kind == kind;
        if !crosses(goal) {
            return None;
        }
        let n = self.areas.len();
        let left = |a: u32| distance(self.areas[a as usize].centre, to);
        let mut cost = vec![f32::INFINITY; n];
        let mut came = vec![u32::MAX; n];
        let mut depth = vec![0usize; n];
        let mut open = BinaryHeap::new();
        cost[start as usize] = 0.0;
        depth[start as usize] = 1;
        open.push(Nearest(left(start), start));
        let (mut nearest, mut cut) = (start, false);
        let mut found = false;
        while let Some(Nearest(_, a)) = open.pop() {
            if a == goal {
                found = true;
                break;
            }
            if left(a) < left(nearest) {
                nearest = a;
            }
            let d = depth[a as usize];
            for &b in &self.areas[a as usize].borders {
                if !crosses(b) {
                    continue;
                }
                let step = distance(self.areas[a as usize].centre, self.areas[b as usize].centre);
                let c = cost[a as usize] + step;
                if c >= cost[b as usize] {
                    continue;
                }
                if d >= MOST_AREAS {
                    cut = true;
                    continue;
                }
                (cost[b as usize], came[b as usize], depth[b as usize]) = (c, a, d + 1);
                open.push(Nearest(c + left(b), b));
            }
        }
        let end = match (found, cut) {
            (true, _) => goal,
            (false, true) if self.joins(kind, start, goal) => nearest,
            (false, _) => return None,
        };
        let mut areas = vec![end];
        while let Some(&a) = areas.last()
            && came[a as usize] != u32::MAX
        {
            areas.push(came[a as usize]);
        }
        areas.reverse();
        Some(Chain { areas, cut: !found })
    }

    /// Whether any chain of areas of `kind` joins `from` to `to`, however
    /// long.
    fn joins(&self, kind: RegionKind, from: u32, to: u32) -> bool {
        let mut seen = vec![false; self.areas.len()];
        seen[from as usize] = true;
        let mut open = vec![from];
        while let Some(a) = open.pop() {
            if a == to {
                return true;
            }
            for &b in &self.areas[a as usize].borders {
                if !seen[b as usize] && self.areas[b as usize].kind == kind {
                    seen[b as usize] = true;
                    open.push(b);
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pathing;

    /// The areas of a map `side` tiles across whose row-major tiles are
    /// land (1) or water (2).
    fn areas(side: usize, bits: Vec<u8>) -> PathAreas {
        Pathing::of_tiles(side, bits).path_areas().clone()
    }

    #[test]
    fn open_land_is_cut_into_squares_as_wide_as_the_map_allows() {
        // 64 tiles of one kind: one rectangle, cut into 6 × 6 pieces of
        // 10 or 11.
        let areas = areas(64, vec![1; 64 * 64]);
        assert_eq!(areas.areas.len(), 36);
        assert!(areas.areas.iter().all(|a| (100..=121).contains(&a.tiles)));
        let corner = &areas.areas[areas.at([1.0, 1.0]).unwrap() as usize];
        assert_eq!(corner.centre, [10.0, 10.0]);
        assert_eq!(corner.borders.len(), 2);
    }

    #[test]
    fn a_strip_too_small_for_an_area_is_one_alone_on_its_water() {
        // A 2-tile-wide strip of water down the middle.
        let side = 20;
        let mut bits = vec![1u8; side * side];
        for y in 0..side {
            bits[y * side + 9] = 2;
            bits[y * side + 10] = 2;
        }
        let areas = areas(side, bits);
        let water = areas.at([19.0, 5.0]).unwrap();
        assert_eq!(areas.areas[water as usize].kind, RegionKind::Water);
        assert_eq!(areas.at([19.0, 35.0]), Some(water));
        assert!(areas.in_or_beside(water, [17.0, 5.0]));
    }

    #[test]
    fn chains_go_round_what_they_cant_cross() {
        // Water across the middle but for a gap at the right.
        let side = 40;
        let mut bits = vec![1u8; side * side];
        for x in 0..35 {
            for y in 18..22 {
                bits[y * side + x] = 2;
            }
        }
        let areas = areas(side, bits);
        let chain = areas.chain([5.0, 5.0], [5.0, 75.0]).unwrap();
        assert!(!chain.cut);
        assert_eq!(chain.areas.first(), areas.at([5.0, 5.0]).as_ref());
        assert_eq!(chain.areas.last(), areas.at([5.0, 75.0]).as_ref());
        // It goes by the gap.
        let passes = |a: &u32| areas.areas[*a as usize].centre[0] > 70.0;
        assert!(chain.areas.iter().any(passes));
        // No chain leads from the water to land.
        assert_eq!(areas.chain([5.0, 40.0], [5.0, 5.0]), None);
    }

    /// Rows of land 3 tiles deep between rows of water, joined at
    /// alternate ends: a corridor winding through hundreds of areas, its
    /// last stretch walled off where `walled`.
    fn corridor(walled: bool) -> PathAreas {
        let side = 200;
        let mut bits = vec![1u8; side * side];
        for y in (3..side).step_by(4) {
            let wall = walled && y == 195;
            let gap = if y % 8 == 3 && !wall { side - 1 } else { 0 };
            for x in (0..side).filter(|&x| x != gap || wall) {
                bits[y * side + x] = 2;
            }
        }
        areas(side, bits)
    }

    #[test]
    fn a_chain_longer_than_254_areas_is_cut_at_the_nearest_reached() {
        let areas = corridor(false);
        let (from, to) = ([1.0, 1.0], [1.0, 2.0 * 197.0 + 1.0]);
        let chain = areas.chain(from, to).unwrap();
        // It stops at the nearest of the areas it reached.
        assert!(chain.cut && chain.areas.len() <= MOST_AREAS);
        let left = |a: u32| distance(areas.areas[a as usize].centre, to);
        let end = left(*chain.areas.last().unwrap());
        assert!(chain.areas.iter().all(|&a| left(a) >= end));
        // Not so a short way along it.
        let chain = areas.chain(from, [1.0, 2.0 * 9.0 + 1.0]).unwrap();
        assert!(!chain.cut);
    }

    #[test]
    fn no_chain_leads_past_the_limit_to_ground_cut_off() {
        let areas = corridor(true);
        let to = [1.0, 2.0 * 197.0 + 1.0];
        assert_eq!(areas.chain([1.0, 1.0], to), None);
    }
}
