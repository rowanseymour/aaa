//! The patches of open ground a map is cut into for computer players to
//! plan over, as the map stores them (`ai_map` in [`rmp.ksy`]), or cut
//! afresh for a map stored without them.
//!
//! [`rmp.ksy`]: ../../../docs/formats/rmp.ksy

use std::collections::{BinaryHeap, VecDeque};

use tgck::map::Terrain;

use crate::TileTerrains;
use crate::cutting::{cut_afresh, masses};
use crate::nearest::{Nearest, distance};
use crate::tile::UNGROUPED;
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
pub(crate) const NONE: u32 = UNGROUPED;

/// One patch of ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The middle of its ground, which can lie outside it where its ground
    /// bends round.
    pub centre: [f32; 2],
    /// The regions next to it, with the distance between the centres.
    pub neighbours: Vec<(usize, f32)>,
    /// Which island it's on, by index into [`Regions::islands`]: the mass
    /// of ground of its kind, land, water or blocked. None for a region
    /// with no tiles whose centre is off the map.
    pub island: Option<usize>,
}

/// A map's regions, and which tile is in which.
#[derive(Debug, Clone, Default)]
pub struct Regions {
    pub regions: Vec<Region>,
    /// The regions of each island, most tiles first.
    pub islands: Vec<Vec<usize>>,
    pub(crate) side: usize,
    /// Row-major, each tile's region, or [`NONE`].
    pub(crate) tiles: Vec<u32>,
    /// Each region's kind of ground.
    kinds: Vec<RegionKind>,
    /// Whether each region is a bottleneck: see [`Regions::bottleneck`].
    bottlenecks: Vec<bool>,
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
            _ => return Regions::cut(pathing, terrains),
        };
        Regions::with_islands(pathing, terrains, regions, tiles)
    }

    /// The regions cut afresh from the ground `pathing` and `terrains`
    /// have, as for a map stored without any.
    pub fn cut(pathing: &Pathing, terrains: &TileTerrains) -> Regions {
        let (regions, tiles) = cut_afresh(pathing, terrains);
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
            bottlenecks: Vec::new(),
        };
        out.find_islands(pathing, terrains);
        out.find_bottlenecks(pathing.area_rules().bottleneck_depth);
        out
    }

    /// Finds each region's kind of ground, and groups the regions into
    /// islands: the masses of ground of one kind their tiles join along
    /// tile edges ([`computer-players#islands`]), most tiles first.
    ///
    /// [`computer-players#islands`]: ../../../docs/spec/computer-players.toml
    fn find_islands(&mut self, pathing: &Pathing, terrains: &TileTerrains) {
        // A centre can lie outside its own region, even on another mass,
        // so such a region is placed by a tile of its own.
        let mut first = vec![None; self.regions.len()];
        for (i, &r) in self.tiles.iter().enumerate() {
            if r != NONE && first[r as usize].is_none() {
                first[r as usize] = Some(Tile::of_index(i, self.side).centre());
            }
        }
        let places: Vec<Option<usize>> = (self.regions.iter().enumerate())
            .map(|(r, region)| {
                let place = match first[r] {
                    Some(own) if self.at(region.centre) != Some(r) => own,
                    _ => region.centre,
                };
                Tile::at(place).index(self.side)
            })
            .collect();
        let tile_kinds = kinds(pathing, terrains);
        self.kinds = (places.iter())
            .map(|p| p.map_or(RegionKind::Blocked, |i| tile_kinds[i]))
            .collect();
        let masses = masses(self.side, &tile_kinds);
        let mut size = vec![0usize; masses.iter().map(|&m| m as usize + 1).max().unwrap_or(0)];
        for &m in &masses {
            size[m as usize] += 1;
        }
        let mut islands: Vec<(u32, Vec<usize>)> = Vec::new();
        for (r, place) in places.iter().enumerate() {
            let Some(&mass) = place.and_then(|i| masses.get(i)) else {
                continue;
            };
            match islands.iter_mut().find(|(m, _)| *m == mass) {
                Some((_, island)) => island.push(r),
                None => islands.push((mass, vec![r])),
            }
        }
        // Masses are numbered in the order they're found, which settles a
        // tie between two of the same size.
        islands.sort_by_key(|&(m, _)| (std::cmp::Reverse(size[m as usize]), m));
        for (n, (_, island)) in islands.iter().enumerate() {
            for &r in island {
                self.regions[r].island = Some(n);
            }
        }
        self.islands = islands.into_iter().map(|(_, island)| island).collect();
    }

    /// Region `r`'s kind of ground.
    pub fn kind(&self, r: usize) -> RegionKind {
        self.kinds[r]
    }

    /// Whether region `r` is a bottleneck: two of its neighbours on its
    /// island can't reach each other around it within the data's depth
    /// (computer-players#bottleneck-regions).
    pub fn bottleneck(&self, r: usize) -> bool {
        self.bottlenecks.get(r).copied().unwrap_or(false)
    }

    /// Marks each land region whose neighbours on its island can't all
    /// reach each other within `depth` steps over that island without it.
    fn find_bottlenecks(&mut self, depth: u32) {
        let count = self.regions.len();
        let mut steps = vec![None; count];
        let mut queue = VecDeque::new();
        self.bottlenecks = (0..count)
            .map(|r| {
                let Some(island) = self.regions[r].island else {
                    return false;
                };
                let on_island = |n: usize| self.regions[n].island == Some(island);
                let mut around: Vec<usize> = (self.regions[r].neighbours.iter())
                    .map(|&(n, _)| n)
                    .filter(|&n| n != r && on_island(n))
                    .collect();
                around.sort_unstable();
                around.dedup();
                // A map's stored neighbours needn't be listed both ways, so
                // each neighbour is searched from.
                around.iter().any(|&from| {
                    steps.fill(None);
                    steps[from] = Some(0);
                    queue.clear();
                    queue.push_back(from);
                    while let Some(at) = queue.pop_front() {
                        let Some(s) = steps[at].filter(|&s| s < depth) else {
                            continue;
                        };
                        for &(n, _) in &self.regions[at].neighbours {
                            if n != r && steps[n].is_none() && on_island(n) {
                                steps[n] = Some(s + 1);
                                queue.push_back(n);
                            }
                        }
                    }
                    around.iter().any(|&b| steps[b].is_none())
                })
            })
            .collect();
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

    /// The regions of the land island with the most tiles.
    pub fn main_island(&self) -> &[usize] {
        (self.islands.iter())
            .find(|i| self.kinds[i[0]] == RegionKind::Land)
            .map_or(&[], Vec::as_slice)
    }

    /// How many steps from region to region each region is from `from`;
    /// `None` for those it can't reach.
    pub fn steps(&self, from: usize) -> Vec<Option<u32>> {
        self.steps_through(from, |_| true)
    }

    /// As [`Regions::steps`], going on only through the regions that
    /// `open` lets in; those it doesn't are out of reach.
    pub fn steps_through(&self, from: usize, open: impl Fn(usize) -> bool) -> Vec<Option<u32>> {
        let mut out = vec![None; self.regions.len()];
        let Some(first) = out.get_mut(from) else {
            return out;
        };
        *first = Some(0);
        let mut queue = VecDeque::from([from]);
        while let Some(r) = queue.pop_front() {
            let next = out[r].map_or(0, |s| s + 1);
            for &(n, _) in &self.regions[r].neighbours {
                if out[n].is_none() && open(n) {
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
pub(crate) fn kinds(pathing: &Pathing, terrains: &TileTerrains) -> Vec<RegionKind> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(side: usize) -> TileTerrains {
        TileTerrains::uniform(side, Default::default())
    }

    #[test]
    fn a_map_stored_without_regions_is_cut_into_rectangles_of_one_kind() {
        let mut pathing = Pathing::uniform(48, Domain::Land);
        for y in 0..48 {
            pathing.set(Tile::new(47, y), Domain::Naval);
        }
        let regions = Regions::cut(&pathing, &plain(pathing.side));
        // 47 columns of land cut into 5 × 5 pieces no more than 11 a side,
        // and a strip of water too thin for a region but alone on its mass.
        assert_eq!(regions.regions.len(), 26);
        let water = regions.at(Tile::new(47, 0).centre()).unwrap();
        assert_eq!(regions.regions[water].island, Some(1));
        assert_eq!(regions.regions[water].neighbours.len(), 5);
        let corner = regions.at([1.0, 1.0]).unwrap();
        assert_eq!(regions.regions[corner].centre, [9.0, 9.0]);
        assert_eq!(regions.regions[corner].neighbours.len(), 2);
        // The land, then the strip of water.
        assert_eq!(regions.islands.len(), 2);
        assert_eq!(regions.main_island().len(), 25);
    }

    #[test]
    fn land_split_by_water_is_cut_into_regions_on_each_island() {
        let mut pathing = Pathing::uniform(24, Domain::Land);
        for y in 0..24 {
            for x in 10..15 {
                pathing.set(Tile::new(x, y), Domain::Naval);
            }
        }
        let regions = Regions::cut(&pathing, &plain(pathing.side));
        let west = regions.at(Tile::new(2, 2).centre()).unwrap();
        let east = regions.at(Tile::new(20, 2).centre()).unwrap();
        assert_ne!(west, east);
        // Two banks and the water between.
        assert_eq!(regions.islands.len(), 3);
        let island = |r: usize| regions.regions[r].island;
        assert!(island(west).is_some() && island(east).is_some());
        assert_ne!(island(west), island(east));
        // A region borders only its own island, or ground of another kind.
        for (r, region) in regions.regions.iter().enumerate() {
            for &(n, _) in &region.neighbours {
                assert!(island(r) == island(n) || regions.kind(r) != regions.kind(n));
            }
        }
    }

    #[test]
    fn an_islet_too_small_for_a_region_is_one_on_its_own() {
        let mut pathing = Pathing::uniform(24, Domain::Naval);
        for (x, y) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            pathing.set(Tile::new(x, y), Domain::Land);
        }
        let regions = Regions::cut(&pathing, &plain(pathing.side));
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
        let regions = Regions::cut(&pathing, &terrains);
        let ford = regions.at(Tile::new(12, 12).centre()).unwrap();
        assert_eq!(regions.kind(ford), RegionKind::Water);
        let west = regions.at(Tile::new(2, 2).centre()).unwrap();
        assert_eq!(regions.kind(west), RegionKind::Land);
        // Land units can wade across, but the banks are islands apart.
        let east = regions.at(Tile::new(20, 2).centre()).unwrap();
        let island = |r: usize| regions.regions[r].island;
        assert_ne!(island(west), island(east));
        assert_ne!(island(ford), island(west));
    }

    #[test]
    fn the_main_island_is_the_land_island_with_the_most_tiles() {
        // A strip of land cut in two regions to the north, and one region
        // of more tiles to the south.
        let mut pathing = Pathing::uniform(24, Domain::Naval);
        for x in 0..24 {
            pathing.set(Tile::new(x, 0), Domain::Land);
        }
        for y in 10..24 {
            for x in 0..3 {
                pathing.set(Tile::new(x, y), Domain::Land);
            }
        }
        let at = |x: i32, y: i32| Region {
            centre: Tile::new(x, y).centre(),
            neighbours: Vec::new(),
            island: None,
        };
        let tiles = (0..24 * 24)
            .map(|i| match (i % 24, i / 24) {
                (0..12, 0) => 0,
                (_, 0) => 1,
                (0..3, 10..) => 3,
                _ => 2,
            })
            .collect();
        let laid = vec![at(5, 0), at(18, 0), at(12, 5), at(1, 16)];
        let regions = Regions::with_islands(&pathing, &plain(24), laid, tiles);
        // The sea is largest of all, but not land.
        assert_eq!(regions.islands[0], [2]);
        assert_eq!(regions.main_island(), [3]);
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
        assert_eq!(regions.islands.len(), 3);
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

    /// `count` regions in a ring round a map, each next to the one before
    /// and after it, plus `extra` neighbour pairs.
    fn ring(count: usize, extra: &[(usize, usize)]) -> Regions {
        let pathing = Pathing::uniform(64, Domain::Land);
        let mut laid: Vec<Region> = (0..count)
            .map(|i| {
                let a = i as f32 / count as f32 * std::f32::consts::TAU;
                Region {
                    centre: [64.0 + 50.0 * libm::cosf(a), 64.0 + 50.0 * libm::sinf(a)],
                    neighbours: Vec::new(),
                    island: None,
                }
            })
            .collect();
        let pairs = (0..count).map(|i| (i, (i + 1) % count));
        for (a, b) in pairs.chain(extra.iter().copied()) {
            laid[a].neighbours.push((b, 1.0));
            laid[b].neighbours.push((a, 1.0));
        }
        Regions::laid_out(&pathing, laid)
    }

    #[test]
    fn a_region_is_a_bottleneck_when_its_neighbours_go_far_round_it() {
        // Round a ring of 7, a region's two neighbours are 5 steps apart
        // the other way, the data's depth; round a ring of 8, 6, past it.
        let small = ring(7, &[]);
        assert!((0..7).all(|r| !small.bottleneck(r)));
        let large = ring(8, &[]);
        assert!((0..8).all(|r| large.bottleneck(r)));
        // A spoke across the ring gives each region a shorter way round.
        let spoked = ring(8, &[(0, 4), (2, 6)]);
        assert!((0..8).all(|r| !spoked.bottleneck(r)));
    }

    #[test]
    fn a_region_on_a_chain_is_a_bottleneck_and_its_ends_are_not() {
        // Cutting a ring open at 0–7 leaves a chain.
        let mut regions = ring(8, &[]);
        regions.regions[0].neighbours.retain(|&(n, _)| n != 7);
        regions.regions[7].neighbours.retain(|&(n, _)| n != 0);
        regions.find_bottlenecks(5);
        assert!(!regions.bottleneck(0) && !regions.bottleneck(7));
        assert!((1..7).all(|r| regions.bottleneck(r)));
    }

    #[test]
    fn neighbours_across_water_dont_make_a_bottleneck() {
        let mut pathing = Pathing::uniform(24, Domain::Land);
        for y in 0..24 {
            for x in 10..15 {
                pathing.set(Tile::new(x, y), Domain::Naval);
            }
        }
        let at = |x: i32| Region {
            centre: Tile::new(x, 5).centre(),
            neighbours: Vec::new(),
            island: None,
        };
        let mut laid = vec![at(2), at(12), at(20)];
        laid[0].neighbours = vec![(1, 1.0)];
        laid[1].neighbours = vec![(0, 1.0), (2, 1.0)];
        laid[2].neighbours = vec![(1, 1.0)];
        let regions = Regions::laid_out(&pathing, laid);
        assert_eq!(regions.kind(1), RegionKind::Water);
        assert!((0..3).all(|r| !regions.bottleneck(r)));
    }
}
