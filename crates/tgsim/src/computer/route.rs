//! Whether a unit's way to an attack is blocked by an enemy building
//! that fights, on or near the regions it would cross.

use std::collections::VecDeque;

use tgmap::Regions;

use super::picture::{Picture, combat_value, fixed};
use crate::Piece;

/// For each region, whether it holds an enemy building with combat value
/// that side `picture.player` sees or remembers, or a regiment that
/// stands as one.
pub(super) fn blocking(picture: &Picture) -> Vec<bool> {
    let world = picture.world;
    let mut out = vec![false; world.regions.regions.len()];
    for known in &picture.known {
        let owner = match known.piece {
            Piece::Building(b) => world.buildings[b].owner,
            Piece::Organization(r) if fixed(world, r) => world.organizations[r].owner,
            Piece::Organization(_) => continue,
        };
        if !picture.enemy_of(owner) || combat_value(world, known.piece) <= 0.0 {
            continue;
        }
        if let Some(region) = picture.region(known.at) {
            out[region] = true;
        }
    }
    out
}

/// The first region that blocks the way from region `from` to region
/// `to`: along the shortest chain between them, each region and then
/// those within `depth` steps of it, nearer first. The target's own
/// region is never looked at or passed through.
pub(super) fn blocker(
    regions: &Regions,
    blocking: &[bool],
    from: usize,
    to: usize,
    depth: u32,
) -> Option<usize> {
    let open = |r: usize| regions.kind(r) == regions.kind(from);
    let chain = regions.chain(from, to, open)?;
    let n = regions.regions.len();
    // A region is checked once, but each chain region's search spreads
    // through those already checked from an earlier one.
    let mut checked = vec![false; n];
    for c in chain {
        let mut reached = vec![false; n];
        reached[to] = true;
        reached[c] = true;
        let mut queue = VecDeque::from([(c, 0)]);
        while let Some((r, steps)) = queue.pop_front() {
            if !std::mem::replace(&mut checked[r], true) && blocking[r] {
                return Some(r);
            }
            if steps < depth {
                for &(next, _) in &regions.regions[r].neighbours {
                    if open(next) && !std::mem::replace(&mut reached[next], true) {
                        queue.push_back((next, steps + 1));
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use tgmap::{Domain, Pathing, Region};

    use super::*;

    /// Regions 0 to 4 in a row along y = 5, 5 and 6 above region 0, and
    /// 7 and 8 above region 3, each next to the one before.
    fn regions() -> Regions {
        let pathing = Pathing::uniform(80, Domain::Land);
        let at = |centre: [f32; 2], next: &[usize]| Region {
            centre,
            neighbours: next.iter().map(|&n| (n, 10.0)).collect(),
            island: None,
        };
        let row = (0..5).map(|i| {
            let mut next = Vec::new();
            if i > 0 {
                next.push(i - 1);
            }
            if i < 4 {
                next.push(i + 1);
            }
            if i == 0 {
                next.push(5);
            }
            if i == 3 {
                next.push(7);
            }
            at([5.0 + 10.0 * i as f32, 5.0], &next)
        });
        let above = [
            at([5.0, 15.0], &[0, 6]),
            at([5.0, 25.0], &[5]),
            at([35.0, 15.0], &[3, 8]),
            at([35.0, 25.0], &[7]),
        ];
        Regions::laid_out(&pathing, row.chain(above).collect())
    }

    fn blocks(regions: &[usize]) -> Vec<bool> {
        (0..9).map(|r| regions.contains(&r)).collect()
    }

    #[test]
    fn a_building_on_the_way_blocks_it_and_the_nearest_first() {
        let r = regions();
        assert_eq!(blocker(&r, &blocks(&[]), 0, 4, 2), None);
        assert_eq!(blocker(&r, &blocks(&[2, 3]), 0, 4, 2), Some(2));
        // The unit's own region is the first looked at.
        assert_eq!(blocker(&r, &blocks(&[0, 2]), 0, 4, 2), Some(0));
    }

    #[test]
    fn the_target_region_never_blocks_nor_is_looked_past() {
        let r = regions();
        assert_eq!(blocker(&r, &blocks(&[4]), 0, 4, 2), None);
        assert_eq!(blocker(&r, &blocks(&[3]), 0, 4, 2), Some(3));
        // Region 3 is only reached through the target.
        assert_eq!(blocker(&r, &blocks(&[3]), 0, 2, 2), None);
    }

    #[test]
    fn regions_near_the_way_block_it_within_the_search_depth() {
        let r = regions();
        assert_eq!(blocker(&r, &blocks(&[6]), 0, 2, 2), Some(6));
        assert_eq!(blocker(&r, &blocks(&[6]), 0, 2, 1), None);
        assert_eq!(blocker(&r, &blocks(&[5, 6]), 1, 3, 2), Some(5));
        // Region 8 is two steps off region 3, though further from where
        // the way starts.
        assert_eq!(blocker(&r, &blocks(&[8]), 0, 4, 2), Some(8));
    }
}
