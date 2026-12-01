//! The patches of open ground a map is cut into for computer players to
//! plan over, as the map stores them (`ai_map` in [`rmp.ksy`]), or cut
//! afresh for a map stored without them.
//!
//! [`rmp.ksy`]: https://github.com/rowanseymour/aaa/blob/main/docs/formats/rmp.ksy

use std::collections::{BinaryHeap, VecDeque};

use tgck::map::Terrain;

use crate::TileTerrains;
use crate::nearest::{Nearest, distance};
use crate::path_areas::{Rect, edge, rectangles, widest};
use crate::{Domain, Pathing, Tile};

/// The kind of ground a region is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    Land,
    Water,
    /// Neither land units nor ships can cross it.
    Blocked,
}

/// Marks a tile in no region.
const NONE: u32 = u32::MAX;

/// One patch of ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The middle of its ground, which can lie outside it where its ground
    /// bends round.
    pub centre: [f32; 2],
    /// The regions next to it, with the distance between the centres.
    pub neighbours: Vec<(usize, f32)>,
    /// Which land mass it's on, by index into [`Regions::islands`]; none
    /// for water.
    pub island: Option<usize>,
}

/// A map's regions, and which tile is in which.
#[derive(Debug, Clone, Default)]
pub struct Regions {
    pub regions: Vec<Region>,
    /// The regions of each land mass, largest first.
    pub islands: Vec<Vec<usize>>,
    side: usize,
    /// Row-major, each tile's region, or [`NONE`].
    tiles: Vec<u32>,
    /// Each region's kind of ground.
    kinds: Vec<RegionKind>,
}

impl Regions {
    /// The regions `terrain` stores, or, without any, those cut afresh
    /// from the ground `pathing` and `terrains` have.
    pub fn new(terrain: &Terrain, pathing: &Pathing, terrains: &TileTerrains) -> Regions {
        let stored = terrain.ai_map.as_ref().and_then(|m| m.data.as_ref());
        let (regions, tiles) = match stored {
            Some(data) if !data.regions.is_empty() => {
                let side = terrain.side;
                let mut tiles = vec![NONE; side * side];
                // A block naming no region there is leaves its tiles in none.
                let blocks = data
                    .blocks
                    .iter()
                    .filter(|b| (b.region as usize) < data.regions.len());
                for block in blocks {
                    let [top, right, bottom, left] = block.sides.each_ref().map(|s| s.bound);
                    for y in top..=bottom {
                        for x in left..=right {
                            if let Some(i) = Tile::new(x.into(), y.into()).index(side) {
                                tiles[i] = block.region;
                            }
                        }
                    }
                }
                let regions = (data.regions.iter())
                    .map(|r| Region {
                        centre: r.center,
                        neighbours: (r.neighbors.iter())
                            .filter(|(n, _)| (*n as usize) < data.regions.len())
                            .map(|&(n, d)| (n as usize, d))
                            .collect(),
                        island: None,
                    })
                    .collect();
                (regions, tiles)
            }
            _ => cut_afresh(pathing, terrains),
        };
        Regions::with_islands(pathing, terrains, regions, tiles)
    }

    /// Regions laid out by hand, each tile in the region whose centre is
    /// nearest, for tests.
    pub fn laid_out(pathing: &Pathing, regions: Vec<Region>) -> Regions {
        let side = pathing.side;
        let tiles = (0..side * side)
            .map(|i| {
                let at = Tile::of_index(i, side).centre();
                let near = (regions.iter().enumerate())
                    .min_by(|(_, a), (_, b)| {
                        distance(a.centre, at).total_cmp(&distance(b.centre, at))
                    })
                    .map(|(r, _)| r as u32);
                near.unwrap_or(NONE)
            })
            .collect();
        Regions::with_islands(pathing, &TileTerrains::default(), regions, tiles)
    }

    /// `regions`, with each of the row-major `tiles` in one or none, grouped
    /// into land masses.
    fn with_islands(
        pathing: &Pathing,
        terrains: &TileTerrains,
        regions: Vec<Region>,
        tiles: Vec<u32>,
    ) -> Regions {
        let mut out = Regions {
            regions,
            islands: Vec::new(),
            side: pathing.side,
            tiles,
            kinds: Vec::new(),
        };
        out.find_islands(pathing, terrains);
        out
    }

    /// Finds each region's kind of ground, and groups the land regions
    /// into land masses: those a land mover could get between.
    fn find_islands(&mut self, pathing: &Pathing, terrains: &TileTerrains) {
        // A centre can lie outside its own region, even on another mass,
        // so such a region is placed by a tile of its own.
        let mut first = vec![None; self.regions.len()];
        for (i, &r) in self.tiles.iter().enumerate() {
            if r != NONE && first[r as usize].is_none() {
                first[r as usize] = Some(Tile::of_index(i, self.side).centre());
            }
        }
        let places: Vec<[f32; 2]> = (self.regions.iter().enumerate())
            .map(|(r, region)| match first[r] {
                Some(own) if self.at(region.centre) != Some(r) => own,
                _ => region.centre,
            })
            .collect();
        let tile_kinds = kinds(pathing, terrains);
        self.kinds = (places.iter())
            .map(|&p| {
                Tile::at(p)
                    .index(self.side)
                    .map_or(RegionKind::Blocked, |i| tile_kinds[i])
            })
            .collect();
        let mut islands: Vec<Vec<usize>> = Vec::new();
        for (r, &place) in places.iter().enumerate() {
            if self.kinds[r] != RegionKind::Land {
                continue;
            }
            let found =
                (islands.iter_mut()).find(|i| pathing.joined(Domain::Land, places[i[0]], place));
            match found {
                Some(island) => island.push(r),
                None => islands.push(vec![r]),
            }
        }
        islands.sort_by_key(|i| std::cmp::Reverse(i.len()));
        for (n, island) in islands.iter().enumerate() {
            for &r in island {
                self.regions[r].island = Some(n);
            }
        }
        self.islands = islands;
    }

    /// Region `r`'s kind of ground.
    pub fn kind(&self, r: usize) -> RegionKind {
        self.kinds[r]
    }

    /// The region `at` is in, if any.
    pub fn at(&self, at: [f32; 2]) -> Option<usize> {
        let i = Tile::at(at).index(self.side)?;
        let r = *self.tiles.get(i)?;
        (r != NONE).then_some(r as usize)
    }

    /// The tiles in any of `regions`, in one pass over the map.
    pub fn tiles_in<'a>(&'a self, regions: &'a [usize]) -> impl Iterator<Item = Tile> + 'a {
        let side = self.side;
        (self.tiles.iter().enumerate())
            .filter(move |&(_, &r)| r != NONE && regions.contains(&(r as usize)))
            .map(move |(i, _)| Tile::of_index(i, side))
    }

    /// The regions of the largest land mass.
    pub fn main_island(&self) -> &[usize] {
        self.islands.first().map_or(&[], Vec::as_slice)
    }

    /// How many steps from region to region each region is from `from`;
    /// `None` for those it can't reach.
    pub fn steps(&self, from: usize) -> Vec<Option<u32>> {
        let mut out = vec![None; self.regions.len()];
        let Some(first) = out.get_mut(from) else {
            return out;
        };
        *first = Some(0);
        let mut queue = VecDeque::from([from]);
        while let Some(r) = queue.pop_front() {
            let next = out[r].map_or(0, |s| s + 1);
            for &(n, _) in &self.regions[r].neighbours {
                if out[n].is_none() {
                    out[n] = Some(next);
                    queue.push_back(n);
                }
            }
        }
        out
    }

    /// How far each region is from `from`, summed from centre to centre
    /// along the shortest way; infinite for those it can't reach.
    pub fn travel(&self, from: usize) -> Vec<f32> {
        self.travel_through(from, |_| true)
    }

    /// As [`Regions::travel`], going on only through the regions that
    /// `open` lets in; those it doesn't are infinitely far.
    pub fn travel_through(&self, from: usize, open: impl Fn(usize) -> bool) -> Vec<f32> {
        let mut out = vec![f32::INFINITY; self.regions.len()];
        if from >= out.len() {
            return out;
        }
        out[from] = 0.0;
        let mut heap = BinaryHeap::from([Nearest(0.0, from)]);
        while let Some(Nearest(d, r)) = heap.pop() {
            if d > out[r] {
                continue;
            }
            for &(n, step) in &self.regions[r].neighbours {
                if !open(n) {
                    continue;
                }
                let further = d + step;
                if further < out[n] {
                    out[n] = further;
                    heap.push(Nearest(further, n));
                }
            }
        }
        out
    }

    /// The regions on the shortest way, centre to centre, from `from` up
    /// to but not including `to`, going only through those `open` lets
    /// in; none when `to` can't be reached.
    pub fn chain(
        &self,
        from: usize,
        to: usize,
        open: impl Fn(usize) -> bool,
    ) -> Option<Vec<usize>> {
        let n = self.regions.len();
        if from >= n || to >= n {
            return None;
        }
        let mut far = vec![f32::INFINITY; n];
        let mut came = vec![usize::MAX; n];
        far[from] = 0.0;
        let mut heap = BinaryHeap::from([Nearest(0.0, from)]);
        while let Some(Nearest(d, r)) = heap.pop() {
            if r == to {
                break;
            }
            if d > far[r] {
                continue;
            }
            for &(next, step) in &self.regions[r].neighbours {
                if next != to && !open(next) {
                    continue;
                }
                if d + step < far[next] {
                    far[next] = d + step;
                    came[next] = r;
                    heap.push(Nearest(d + step, next));
                }
            }
        }
        if from != to && came[to] == usize::MAX {
            return None;
        }
        let mut out = Vec::new();
        let mut at = to;
        while at != from {
            at = came[at];
            out.push(at);
        }
        out.reverse();
        Some(out)
    }
}

/// Each tile's kind, whatever stands on it: by who can cross it, else, for
/// one both land units and ships can, by its terrain.
fn kinds(pathing: &Pathing, terrains: &TileTerrains) -> Vec<RegionKind> {
    let side = pathing.side;
    (0..side * side)
        .map(|i| {
            let tile = Tile::of_index(i, side);
            let land = pathing.crossable(tile, Domain::Land);
            match (land, pathing.crossable(tile, Domain::Naval)) {
                (true, false) => RegionKind::Land,
                (false, true) => RegionKind::Water,
                (false, false) => RegionKind::Blocked,
                (true, true) => {
                    let terrain = terrains.get(terrains.at(tile.centre()));
                    match (terrain.water, terrain.mountain) {
                        (true, _) => RegionKind::Water,
                        (_, true) => RegionKind::Blocked,
                        _ => RegionKind::Land,
                    }
                }
            }
        })
        .collect()
}

/// Each tile's mass: the tiles of its kind it joins along tile edges.
fn masses(side: usize, kinds: &[RegionKind]) -> Vec<u32> {
    let mut out = vec![NONE; kinds.len()];
    let mut next = 0;
    for start in 0..kinds.len() {
        if out[start] != NONE {
            continue;
        }
        out[start] = next;
        let mut open = vec![start];
        while let Some(i) = open.pop() {
            let (x, y) = (i % side, i / side);
            let beside = [
                (x > 0).then(|| i - 1),
                (x + 1 < side).then(|| i + 1),
                (y > 0).then(|| i - side),
                (y + 1 < side).then(|| i + side),
            ];
            for j in beside.into_iter().flatten() {
                if out[j] == NONE && kinds[j] == kinds[i] {
                    out[j] = next;
                    open.push(j);
                }
            }
        }
        next += 1;
    }
    out
}

/// `r` cut into even pieces no longer than `widest` along a side, the
/// k-th of n ending k × its length ÷ n along, rounded down.
fn cut(r: Rect, widest: usize) -> Vec<Rect> {
    let spans = |start: usize, length: usize| {
        let n = length.div_ceil(widest);
        (0..n)
            .map(|k| {
                (
                    start + k * length / n,
                    (k + 1) * length / n - k * length / n,
                )
            })
            .collect::<Vec<_>>()
    };
    let (xs, ys) = (spans(r.x, r.w), spans(r.y, r.h));
    xs.iter()
        .flat_map(|&(x, w)| ys.iter().map(move |&(y, h)| Rect { x, y, w, h }))
        .collect()
}

/// Regions cut as the map is when saved: rectangles of one kind of ground,
/// cut down to a size the map's width sets, those too small joined to a
/// neighbour of their kind.
fn cut_afresh(pathing: &Pathing, terrains: &TileTerrains) -> (Vec<Region>, Vec<u32>) {
    let side = pathing.side;
    let rules = pathing.area_rules();
    let kinds = kinds(pathing, terrains);
    let bits: Vec<u8> = kinds.iter().map(|&k| k as u8).collect();
    let pieces: Vec<Rect> = rectangles(side, &bits, rules)
        .into_iter()
        .flat_map(|r| cut(r, widest(side, rules)))
        .collect();
    let (tiles, sizes) = settle(side, &kinds, &pieces, rules);
    let mut sums = vec![[0.0f32; 2]; sizes.len()];
    for (i, &r) in tiles.iter().enumerate() {
        let [x, y] = Tile::of_index(i, side).centre();
        let sum = &mut sums[r as usize];
        *sum = [sum[0] + x, sum[1] + y];
    }
    let mut regions: Vec<Region> = (sums.iter().zip(&sizes))
        .map(|(&[x, y], &n)| Region {
            centre: [x / n as f32, y / n as f32],
            neighbours: Vec::new(),
            island: None,
        })
        .collect();
    for i in 0..tiles.len() {
        let (x, y) = (i % side, i / side);
        let next = [
            (x + 1 < side).then(|| i + 1),
            (y + 1 < side).then(|| i + side),
        ];
        for j in next.into_iter().flatten() {
            let (a, b) = (tiles[i] as usize, tiles[j] as usize);
            if a != b && !regions[a].neighbours.iter().any(|&(n, _)| n == b) {
                let d = distance(regions[a].centre, regions[b].centre);
                regions[a].neighbours.push((b, d));
                regions[b].neighbours.push((a, d));
            }
        }
    }
    (regions, tiles)
}

/// Which region each row-major tile `pieces` cover is in, and how many
/// tiles each region has: pieces big enough are regions of their own, and
/// the rest join a neighbour of their kind, going round until all have.
fn settle(
    side: usize,
    kinds: &[RegionKind],
    pieces: &[Rect],
    rules: &tgdata::AreaRules,
) -> (Vec<u32>, Vec<u32>) {
    let masses = masses(side, kinds);
    let mut tiles = vec![NONE; side * side];
    let mut sizes: Vec<u32> = Vec::new();
    // Which masses have a region.
    let mut settled = vec![false; masses.iter().map(|&m| m as usize + 1).max().unwrap_or(0)];
    let found = |r: Rect,
                 tiles: &mut Vec<u32>,
                 sizes: &mut Vec<u32>,
                 settled: &mut Vec<bool>,
                 joining: Option<u32>| {
        let region = joining.unwrap_or_else(|| {
            sizes.push(0);
            sizes.len() as u32 - 1
        });
        for i in r.tiles(side) {
            tiles[i] = region;
        }
        sizes[region as usize] += (r.w * r.h) as u32;
        settled[masses[r.y * side + r.x] as usize] = true;
    };
    let mut waiting = Vec::new();
    for &r in pieces {
        let big = (r.w * r.h) as u32 >= rules.least_tiles
            && r.w as u32 >= rules.least_width
            && r.h as u32 >= rules.least_width;
        if big {
            found(r, &mut tiles, &mut sizes, &mut settled, None);
        } else {
            waiting.push(r);
        }
    }
    while !waiting.is_empty() {
        let mut left = Vec::new();
        for &r in &waiting {
            let kind = kinds[r.y * side + r.x];
            let mut shared: Vec<(u32, u32)> = Vec::new();
            let mut too_big = false;
            for (x, y) in edge(r, side) {
                let region = tiles[y * side + x];
                if region == NONE || kinds[y * side + x] != kind {
                    continue;
                }
                if sizes[region as usize] > rules.most_joined {
                    too_big = true;
                    continue;
                }
                match shared.iter_mut().find(|(s, _)| *s == region) {
                    Some((_, n)) => *n += 1,
                    None => shared.push((region, 1)),
                }
            }
            // The longest border, then the smaller region.
            let best = (shared.iter())
                .min_by_key(|&&(s, n)| (std::cmp::Reverse(n), sizes[s as usize]))
                .map(|&(s, _)| s);
            let unsettled = !settled[masses[r.y * side + r.x] as usize];
            if best.is_some() || too_big || unsettled {
                found(r, &mut tiles, &mut sizes, &mut settled, best);
            } else {
                left.push(r);
            }
        }
        // Each round settles one at least, since a mass with a region has
        // a waiting piece beside one; this only guards against looping.
        if left.len() == waiting.len() {
            found(left.remove(0), &mut tiles, &mut sizes, &mut settled, None);
        }
        waiting = left;
    }
    (tiles, sizes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn afresh(pathing: &Pathing, terrains: &TileTerrains) -> Regions {
        let (regions, tiles) = cut_afresh(pathing, terrains);
        Regions::with_islands(pathing, terrains, regions, tiles)
    }

    fn plain(side: usize) -> TileTerrains {
        TileTerrains::uniform(side, Default::default())
    }

    fn rect(x: usize, y: usize, w: usize, h: usize) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn a_map_stored_without_regions_is_cut_into_rectangles_of_one_kind() {
        let mut pathing = Pathing::uniform(48, Domain::Land);
        for y in 0..48 {
            pathing.set(Tile::new(47, y), Domain::Naval);
        }
        let regions = afresh(&pathing, &plain(pathing.side));
        // 47 columns of land cut into 5 × 5 pieces no more than 11 a side,
        // and a strip of water too thin for a region but alone on its mass.
        assert_eq!(regions.regions.len(), 26);
        let water = regions.at(Tile::new(47, 0).centre()).unwrap();
        assert_eq!(regions.regions[water].island, None);
        assert_eq!(regions.regions[water].neighbours.len(), 5);
        let corner = regions.at([1.0, 1.0]).unwrap();
        assert_eq!(regions.regions[corner].centre, [9.0, 9.0]);
        assert_eq!(regions.regions[corner].neighbours.len(), 2);
        assert_eq!(regions.islands.len(), 1);
    }

    #[test]
    fn land_split_by_water_is_cut_into_regions_on_each_island() {
        let mut pathing = Pathing::uniform(24, Domain::Land);
        for y in 0..24 {
            for x in 10..15 {
                pathing.set(Tile::new(x, y), Domain::Naval);
            }
        }
        let regions = afresh(&pathing, &plain(pathing.side));
        let west = regions.at(Tile::new(2, 2).centre()).unwrap();
        let east = regions.at(Tile::new(20, 2).centre()).unwrap();
        assert_ne!(west, east);
        assert_eq!(regions.islands.len(), 2);
        let island = |r: usize| regions.regions[r].island;
        assert!(island(west).is_some() && island(east).is_some());
        assert_ne!(island(west), island(east));
        // Land regions border only land on their own island, or water.
        for (r, region) in regions.regions.iter().enumerate() {
            for &(n, _) in &region.neighbours {
                let (a, b) = (island(r), island(n));
                assert!(a.is_none() || b.is_none() || a == b);
            }
        }
    }

    #[test]
    fn an_islet_too_small_for_a_region_is_one_on_its_own() {
        let mut pathing = Pathing::uniform(24, Domain::Naval);
        for (x, y) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            pathing.set(Tile::new(x, y), Domain::Land);
        }
        let regions = afresh(&pathing, &plain(pathing.side));
        let islet = regions.at(Tile::new(5, 5).centre()).unwrap();
        assert_eq!(regions.main_island(), [islet]);
        assert_eq!(regions.regions[islet].centre, [12.0, 12.0]);
    }

    #[test]
    fn ground_both_can_cross_is_cut_by_its_terrain() {
        let mut pathing = Pathing::uniform(24, Domain::Land);
        let mut terrains = plain(24);
        let shallows = crate::TileTerrain {
            water: true,
            ..Default::default()
        };
        for y in 0..24 {
            for x in 10..15 {
                pathing.open_to_both(Tile::new(x, y));
                terrains.set(Tile::new(x, y), shallows.clone());
            }
        }
        let regions = afresh(&pathing, &terrains);
        let ford = regions.at(Tile::new(12, 12).centre()).unwrap();
        assert_eq!(regions.kind(ford), RegionKind::Water);
        assert_eq!(regions.regions[ford].island, None);
        let west = regions.at(Tile::new(2, 2).centre()).unwrap();
        assert_eq!(regions.kind(west), RegionKind::Land);
    }

    #[test]
    fn a_small_piece_joins_the_region_it_borders_most() {
        let rules = tgdata::AreaRules::default();
        let kinds = vec![RegionKind::Land; 64];
        // A 1-wide strip between a region it borders 8 along and one it
        // borders 4 along.
        let pieces = [rect(0, 0, 4, 8), rect(5, 0, 3, 4), rect(4, 0, 1, 8)];
        let (tiles, sizes) = settle(8, &kinds, &pieces, &rules);
        assert_eq!(tiles[4], 0);
        assert_eq!(sizes, [40, 12]);
        // Bordering both alike, it joins the smaller.
        let pieces = [rect(0, 0, 4, 8), rect(5, 0, 3, 8), rect(4, 0, 1, 8)];
        let (tiles, _) = settle(8, &kinds, &pieces, &rules);
        assert_eq!(tiles[4], 1);
        // Bordering only regions too big to join, it's one of its own.
        let rules = tgdata::AreaRules {
            most_joined: 20,
            ..rules
        };
        let (tiles, sizes) = settle(8, &kinds, &pieces, &rules);
        assert_eq!(tiles[4], 2);
        assert_eq!(sizes, [32, 24, 8]);
    }

    #[test]
    fn a_region_whose_centre_lies_in_another_is_placed_by_its_own_ground() {
        let mut pathing = Pathing::uniform(24, Domain::Land);
        for y in 0..24 {
            for x in 10..15 {
                pathing.set(Tile::new(x, y), Domain::Naval);
            }
        }
        let tiles = (0..24 * 24)
            .map(|i| match i % 24 {
                0..10 => 0,
                10..15 => 1,
                _ => 2,
            })
            .collect();
        let at = |x: i32| Region {
            centre: Tile::new(x, 5).centre(),
            neighbours: Vec::new(),
            island: None,
        };
        // The east bank's centre is on the west bank.
        let laid = vec![at(2), at(12), at(3)];
        let regions = Regions::with_islands(&pathing, &plain(24), laid, tiles);
        assert_eq!(regions.kind(1), RegionKind::Water);
        assert_eq!(regions.kind(2), RegionKind::Land);
        assert_eq!(regions.islands.len(), 2);
        assert_ne!(regions.regions[0].island, regions.regions[2].island);
    }

    #[test]
    fn a_region_whose_centre_is_built_on_is_still_land() {
        let mut pathing = Pathing::uniform(16, Domain::Land);
        pathing.set_blocked(Tile::new(2, 2));
        let region = Region {
            centre: Tile::new(2, 2).centre(),
            neighbours: Vec::new(),
            island: None,
        };
        let regions = Regions::laid_out(&pathing, vec![region]);
        assert_eq!(regions.regions[0].island, Some(0));
    }

    #[test]
    fn regions_are_counted_out_in_steps_and_travel() {
        let pathing = Pathing::uniform(48, Domain::Land);
        let at = |x: f32| Region {
            centre: [x, 10.0],
            neighbours: Vec::new(),
            island: None,
        };
        let mut laid = vec![at(10.0), at(30.0), at(60.0)];
        laid[0].neighbours = vec![(1, 20.0)];
        laid[1].neighbours = vec![(0, 20.0), (2, 30.0)];
        laid[2].neighbours = vec![(1, 30.0)];
        let regions = Regions::laid_out(&pathing, laid);
        assert_eq!(regions.steps(0), [Some(0), Some(1), Some(2)]);
        assert_eq!(regions.travel(2), [50.0, 30.0, 0.0]);
        let blocked = regions.travel_through(2, |r| r != 1);
        assert_eq!(blocked, [f32::INFINITY, f32::INFINITY, 0.0]);
        assert_eq!(regions.at([58.0, 3.0]), Some(2));
        assert_eq!(regions.main_island(), [0, 1, 2]);
    }
}
