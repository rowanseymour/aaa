//! How a map stored without regions is cut into them: rectangles of one
//! kind of ground, cut down to a size the map's width sets, small ones
//! joined to a neighbour of their kind. "How the map is cut" in
//! `docs/spec/computer-players.toml` has the rules.

use std::cmp::Reverse;

use tgdata::AreaRules;

use crate::nearest::distance;
use crate::regions::{Region, RegionKind, kinds};
use crate::tile::{Tile, UNGROUPED, groups};
use crate::{Pathing, TileTerrains};

/// Marks a tile in no piece or region.
const NONE: u32 = UNGROUPED;

/// A rectangle of tiles: its low corner and its size.
#[derive(Debug, Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Rect {
    /// The row-major indices of its tiles on a map `side` tiles across.
    fn tiles(self, side: usize) -> impl Iterator<Item = usize> {
        (self.y..self.y + self.h)
            .flat_map(move |y| (self.x..self.x + self.w).map(move |x| y * side + x))
    }

    /// The row-major index of its low corner's tile, which gives its kind.
    fn corner(self, side: usize) -> usize {
        self.y * side + self.x
    }

    /// How many tiles it has.
    fn count(self) -> u32 {
        (self.w * self.h) as u32
    }

    /// Whether it's big enough by `rules` to be a region on its own rather
    /// than wait to join one.
    fn stands_alone(self, rules: &AreaRules) -> bool {
        self.count() >= rules.least_tiles
            && self.w as u32 >= rules.least_width
            && self.h as u32 >= rules.least_width
    }
}

/// The regions cut from the ground `pathing` and `terrains` have, and which
/// region each row-major tile is in.
pub(crate) fn cut_afresh(pathing: &Pathing, terrains: &TileTerrains) -> (Vec<Region>, Vec<u32>) {
    let side = pathing.side;
    let rules = pathing.area_rules();
    let kinds = kinds(pathing, terrains);
    let pieces: Vec<Rect> = rectangles(side, &kinds, rules)
        .into_iter()
        .flat_map(|r| cut(r, widest(side, rules)))
        .collect();
    let (tiles, sizes) = settle(side, &kinds, &pieces, rules);
    let centres = centres(side, &tiles, &sizes);
    let regions = (borders(side, &tiles, sizes.len()).into_iter().enumerate())
        .map(|(a, borders)| Region {
            centre: centres[a],
            neighbours: (borders.into_iter())
                .map(|b| (b as usize, distance(centres[a], centres[b as usize])))
                .collect(),
            island: None,
        })
        .collect();
    (regions, tiles)
}

/// The longest side a piece is cut to on a map `side` tiles across.
pub(crate) fn widest(side: usize, rules: &AreaRules) -> usize {
    let w = rules.widest * libm::powf(side as f32 / rules.base_width, rules.width_power);
    (w.round() as usize).max(1)
}

/// The rectangles of one kind of tile covering the map, in the order
/// they're grown: squares from the largest down, each grown right and
/// down as far as its kind goes.
fn rectangles<K: PartialEq + Copy>(side: usize, kinds: &[K], rules: &AreaRules) -> Vec<Rect> {
    let mut covered = vec![false; side * side];
    let mut out = Vec::new();
    // Down to single tiles, so every tile is in one.
    let mut size = rules.first_square.max(1) as usize;
    while size >= 1 {
        for x in 0..side {
            for y in 0..side {
                let kind = kinds[y * side + x];
                let fits = |r: Rect, covered: &[bool]| {
                    r.x + r.w <= side
                        && r.y + r.h <= side
                        && r.tiles(side).all(|i| !covered[i] && kinds[i] == kind)
                };
                let mut r = Rect {
                    x,
                    y,
                    w: size,
                    h: size,
                };
                if !fits(r, &covered) {
                    continue;
                }
                loop {
                    // Only the column or row it would take in.
                    let column = Rect {
                        x: r.x + r.w,
                        w: 1,
                        ..r
                    };
                    let grew_w = fits(column, &covered);
                    if grew_w {
                        r.w += 1;
                    }
                    let row = Rect {
                        y: r.y + r.h,
                        h: 1,
                        ..r
                    };
                    let grew_h = fits(row, &covered);
                    if grew_h {
                        r.h += 1;
                    }
                    if !grew_w && !grew_h {
                        break;
                    }
                }
                for i in r.tiles(side) {
                    covered[i] = true;
                }
                out.push(r);
            }
        }
        let next = match rules.shrink {
            Some([mult, div]) => size * mult as usize / div.max(1) as usize,
            None => size,
        };
        size = if next < size { next } else { size - 1 };
    }
    out
}

/// `r` cut into even pieces no longer than `widest` along a side, the
/// k-th of n ending k × its length ÷ n along, rounded down; column by
/// column from the left, top to bottom in each.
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

/// The tiles just outside `r`'s edges, on the map.
fn edge(r: Rect, side: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for x in r.x..r.x + r.w {
        if r.y > 0 {
            out.push((x, r.y - 1));
        }
        if r.y + r.h < side {
            out.push((x, r.y + r.h));
        }
    }
    for y in r.y..r.y + r.h {
        if r.x > 0 {
            out.push((r.x - 1, y));
        }
        if r.x + r.w < side {
            out.push((r.x + r.w, y));
        }
    }
    out
}

/// How many times each of `items` comes, in the order each first does.
fn tally(items: impl IntoIterator<Item = u32>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for item in items {
        match out.iter_mut().find(|(i, _)| *i == item) {
            Some((_, n)) => *n += 1,
            None => out.push((item, 1)),
        }
    }
    out
}

/// The middle of each region's tiles, `tiles` saying which region each
/// row-major tile of a map `side` tiles across is in and `sizes` how many
/// tiles each has.
fn centres(side: usize, tiles: &[u32], sizes: &[u32]) -> Vec<[f32; 2]> {
    let mut sums = vec![[0.0f32; 2]; sizes.len()];
    for (i, &a) in tiles.iter().enumerate() {
        let [x, y] = Tile::of_index(i, side).centre();
        let sum = &mut sums[a as usize];
        *sum = [sum[0] + x, sum[1] + y];
    }
    (sums.iter().zip(sizes))
        .map(|(sum, &n)| sum.map(|s| s / n as f32))
        .collect()
}

/// The regions sharing a tile edge with each of `n` regions, `tiles`
/// saying which region each row-major tile of a map `side` tiles across
/// is in, each in the order they're come upon.
fn borders(side: usize, tiles: &[u32], n: usize) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); n];
    for i in 0..tiles.len() {
        let (x, y) = (i % side, i / side);
        let next = [
            (x + 1 < side).then(|| i + 1),
            (y + 1 < side).then(|| i + side),
        ];
        for j in next.into_iter().flatten() {
            let (a, b) = (tiles[i], tiles[j]);
            if a != b && !out[a as usize].contains(&b) {
                out[a as usize].push(b);
                out[b as usize].push(a);
            }
        }
    }
    out
}

/// Each tile's mass: the tiles of its kind it joins along tile edges.
pub(crate) fn masses(side: usize, kinds: &[RegionKind]) -> Vec<u32> {
    groups(side, kinds.len(), |_| true, |i, j| kinds[i] == kinds[j])
}

/// Which region each row-major tile `pieces` cover is in, and how many
/// tiles each region has: pieces big enough are regions of their own, and
/// the rest join a neighbour of their kind, the last cut first, going
/// round until all have.
fn settle(
    side: usize,
    kinds: &[RegionKind],
    pieces: &[Rect],
    rules: &AreaRules,
) -> (Vec<u32>, Vec<u32>) {
    let masses = masses(side, kinds);
    let mut piece_of = vec![NONE; side * side];
    for (p, r) in pieces.iter().enumerate() {
        for i in r.tiles(side) {
            piece_of[i] = p as u32;
        }
    }
    let mut s = Settling {
        region_of: vec![NONE; pieces.len()],
        sizes: Vec::new(),
        settled: vec![false; masses.iter().map(|&m| m as usize + 1).max().unwrap_or(0)],
    };
    let mass = |p: usize| masses[pieces[p].corner(side)];
    let (alone, mut waiting): (Vec<usize>, Vec<usize>) =
        (0..pieces.len()).partition(|&p| pieces[p].stands_alone(rules));
    for p in alone {
        s.found(p, pieces[p].count(), mass(p), None);
    }
    waiting.reverse();
    while !waiting.is_empty() {
        let mut left = Vec::new();
        for &p in &waiting {
            let r = pieces[p];
            let kind = kinds[r.corner(side)];
            let region = |i: usize| match piece_of[i] {
                NONE => NONE,
                q => s.region_of[q as usize],
            };
            let beside: Vec<u32> = (edge(r, side).into_iter())
                .map(|(x, y)| y * side + x)
                .filter(|&i| region(i) != NONE && kinds[i] == kind)
                .map(region)
                .collect();
            let joinable = |&g: &u32| s.sizes[g as usize] <= rules.most_joined;
            let too_big = !beside.iter().all(joinable);
            let shared = tally(beside.into_iter().filter(joinable));
            // The longest border, then the smaller region.
            let rank = |&(g, n): &(u32, u32)| (n, Reverse(s.sizes[g as usize]));
            let best = shared.iter().map(rank).max();
            let tied: Vec<u32> = (shared.iter())
                .filter(|e| Some(rank(e)) == best)
                .map(|&(g, _)| g)
                .collect();
            let joining = match tied[..] {
                [] => None,
                [g] => Some(g),
                _ => last_met(p, r, side, &piece_of, &s.region_of, &tied),
            };
            if joining.is_some() || too_big || !s.settled[mass(p) as usize] {
                s.found(p, r.count(), mass(p), joining);
            } else {
                left.push(p);
            }
        }
        // Each round settles one at least, since a mass with a region has
        // a waiting piece beside one; this only guards against looping.
        if left.len() == waiting.len() {
            let p = left.remove(0);
            s.found(p, pieces[p].count(), mass(p), None);
        }
        waiting = left;
    }
    let tiles = (piece_of.iter())
        .map(|&q| match q {
            NONE => NONE,
            q => s.region_of[q as usize],
        })
        .collect();
    (tiles, s.sizes)
}

/// Where the pieces stand as they're settled into regions.
struct Settling {
    /// Each piece's region, once it has one.
    region_of: Vec<u32>,
    /// How many tiles each region has.
    sizes: Vec<u32>,
    /// Which masses have a region.
    settled: Vec<bool>,
}

impl Settling {
    /// Puts piece `p`, of `count` tiles on mass `mass`, in the region
    /// `joining`, or in one of its own.
    fn found(&mut self, p: usize, count: u32, mass: u32, joining: Option<u32>) {
        let region = joining.unwrap_or_else(|| {
            self.sizes.push(0);
            self.sizes.len() as u32 - 1
        });
        self.region_of[p] = region;
        self.sizes[region as usize] += count;
        self.settled[mass as usize] = true;
    }
}

/// Of the `tied` regions, the one piece `p`, standing as `r`, meets last
/// going round its neighbouring pieces: its top, right, bottom and left
/// sides in turn, along each first the pieces cut after it, latest first,
/// then those cut before it from the side's high end back.
fn last_met(
    p: usize,
    r: Rect,
    side: usize,
    piece_of: &[u32],
    region_of: &[u32],
    tied: &[u32],
) -> Option<u32> {
    let (x0, x1, y0, y1) = (r.x, r.x + r.w, r.y, r.y + r.h);
    let across = |y: usize| (x0..x1).rev().map(|x| y * side + x).collect::<Vec<_>>();
    let down = |x: usize| (y0..y1).rev().map(|y| y * side + x).collect::<Vec<_>>();
    let sides = [
        (y0 > 0).then(|| across(y0 - 1)),
        (x1 < side).then(|| down(x1)),
        (y1 < side).then(|| across(y1)),
        (x0 > 0).then(|| down(x0 - 1)),
    ];
    let mut order: Vec<u32> = Vec::new();
    for tiles in sides.into_iter().flatten() {
        let mut along: Vec<u32> = Vec::new();
        for q in tiles.into_iter().map(|i| piece_of[i]) {
            if q != NONE && !along.contains(&q) {
                along.push(q);
            }
        }
        let (mut after, before): (Vec<u32>, Vec<u32>) =
            along.into_iter().partition(|&q| q as usize > p);
        after.sort_unstable_by_key(|&q| Reverse(q));
        order.extend(after);
        order.extend(before);
    }
    let met = |g: u32| order.iter().position(|&q| region_of[q as usize] == g);
    tied.iter().copied().max_by_key(|&g| met(g))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: usize, y: usize, w: usize, h: usize) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn pieces_are_no_wider_than_the_map_allows() {
        let rules = AreaRules::default();
        assert_eq!(widest(64, &rules), 12);
        assert_eq!(widest(128, &rules), 15);
        assert_eq!(widest(256, &rules), 19);
        // Cut evenly, rounding down where each ends, column by column.
        let pieces = cut(rect(0, 0, 23, 12), 12);
        let spans: Vec<_> = pieces.iter().map(|r| (r.x, r.w, r.y, r.h)).collect();
        assert_eq!(spans, [(0, 11, 0, 12), (11, 12, 0, 12)]);
    }

    #[test]
    fn squares_shrink_by_one_without_fast_reduction() {
        // A 7-tile square of land left of an 8-tile one.
        let side = 16;
        let land = |x: usize, y: usize| (x < 7 && y < 7) || (8..16).contains(&x) && y < 8;
        let kinds: Vec<bool> = (0..side * side).map(|i| land(i % side, i / side)).collect();
        let first_land = |rules: &AreaRules| {
            let rects = rectangles(side, &kinds, rules);
            rects
                .into_iter()
                .find(|r| kinds[r.y * side + r.x])
                .map(|r| r.x)
        };
        // 10 then 7: both fit at 7, the left first.
        assert_eq!(first_land(&AreaRules::default()), Some(0));
        // 10, 9, 8: the right one fits first.
        let slow = AreaRules {
            shrink: None,
            ..AreaRules::default()
        };
        assert_eq!(first_land(&slow), Some(8));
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

    /// Which region the tile at `x`, `y` of an 8-tile-wide map is in.
    fn region_at(tiles: &[u32], x: usize, y: usize) -> u32 {
        tiles[y * 8 + x]
    }

    #[test]
    fn on_a_tie_a_piece_joins_the_region_it_meets_last() {
        let rules = AreaRules::default();
        let kinds = vec![RegionKind::Land; 64];
        // A strip between two regions alike: the left side comes after
        // the right.
        let pieces = [rect(0, 0, 3, 3), rect(4, 0, 3, 3), rect(3, 0, 1, 3)];
        let (tiles, _) = settle(8, &kinds, &pieces, &rules);
        assert_eq!(region_at(&tiles, 3, 0), region_at(&tiles, 0, 0));
        // And the bottom after the top.
        let pieces = [rect(0, 0, 3, 3), rect(0, 4, 3, 3), rect(0, 3, 3, 1)];
        let (tiles, _) = settle(8, &kinds, &pieces, &rules);
        assert_eq!(region_at(&tiles, 0, 3), region_at(&tiles, 0, 4));
        // Along a side, those cut before it are met from its high end
        // back...
        let (strip, west, east) = (rect(0, 3, 6, 1), rect(0, 4, 3, 3), rect(3, 4, 3, 3));
        let (tiles, _) = settle(8, &kinds, &[west, east, strip], &rules);
        assert_eq!(region_at(&tiles, 0, 3), region_at(&tiles, 0, 4));
        // ...after those cut after it.
        let (tiles, _) = settle(8, &kinds, &[east, strip, west], &rules);
        assert_eq!(region_at(&tiles, 0, 3), region_at(&tiles, 3, 4));
    }

    #[test]
    fn the_last_piece_cut_joins_first() {
        let rules = AreaRules::default();
        let kinds = vec![RegionKind::Land; 64];
        // A strip between two regions alike, and a piece that would make
        // the left one bigger.
        let (west, east) = (rect(0, 0, 3, 3), rect(4, 0, 3, 3));
        let (strip, below) = (rect(3, 0, 1, 3), rect(0, 3, 3, 1));
        // Cut last, the piece below joins first, so the strip joins the
        // smaller right.
        let (tiles, _) = settle(8, &kinds, &[west, east, strip, below], &rules);
        assert_eq!(region_at(&tiles, 3, 0), region_at(&tiles, 4, 0));
        // Cut first, it joins after the strip has broken the tie left.
        let (tiles, _) = settle(8, &kinds, &[west, east, below, strip], &rules);
        assert_eq!(region_at(&tiles, 3, 0), region_at(&tiles, 0, 0));
    }
}
