//! How the terrain sliders' values become how much of the map each paints,
//! and how that's split among its terrain's variations.

/// What a slider's terrain is, for the caps on water and mountains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Land,
    Mountain,
    Water,
}

/// Each slider's share of the map, `values` being their values: water and
/// mountains held to their caps and what they lose given to land, then
/// each boosted by how much later sliders will paint over it.
pub fn painting_shares(values: &[f32], sorts: &[Sort], caps: [f32; 2]) -> Vec<f32> {
    let total: f32 = values.iter().sum();
    let mut shares: Vec<f32> = (values.iter())
        .map(|v| if total > 0.0 { v / total } else { 0.0 })
        .collect();
    let summed = |shares: &[f32], sort| -> f32 {
        let sorted = shares.iter().zip(sorts).filter(|(_, s)| **s == sort);
        sorted.map(|(share, _)| share).sum()
    };
    let [water_cap, mountain_cap] = caps;
    let (water, mountain, land) = (
        summed(&shares, Sort::Water),
        summed(&shares, Sort::Mountain),
        summed(&shares, Sort::Land),
    );
    let excess_water = (water - water_cap).max(0.0);
    let excess_mountain = (mountain - mountain_cap).max(0.0);
    let factor = |sum: f32, scaled: f32| if sum > 0.0 { scaled } else { 1.0 };
    let water_factor = factor(
        water,
        if excess_water > 0.0 {
            water_cap / water
        } else {
            1.0
        },
    );
    let mountain_factor = factor(
        mountain,
        if excess_mountain > 0.0 {
            mountain_cap / mountain
        } else {
            1.0
        },
    );
    let land_factor = factor(land, 1.0 + (excess_water + excess_mountain) / land);
    for (share, sort) in shares.iter_mut().zip(sorts) {
        *share *= match sort {
            Sort::Water => water_factor,
            Sort::Mountain => mountain_factor,
            Sort::Land => land_factor,
        };
    }
    let mut so_far = 0.0;
    for share in &mut shares {
        so_far += *share;
        *share += *share * (1.0 - so_far);
    }
    shares
}

/// The tiles of `tiles` a slider with painting share `share` paints in
/// each of its terrain's variations, by their `weights`. With `first_only`
/// the first variation has them all.
pub fn variation_budgets(tiles: usize, share: f32, weights: &[f32], first_only: bool) -> Vec<i64> {
    let n = tiles as f32;
    if first_only {
        let mut out = vec![0; weights.len()];
        if let Some(first) = out.first_mut() {
            *first = (n * share) as i64;
        }
        return out;
    }
    let total: f32 = weights.iter().sum();
    (weights.iter())
        .map(|w| match total > 0.0 {
            true => (n * (w / total) * share) as i64,
            false => 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_over_its_cap_gives_the_excess_to_land() {
        let caps = [0.15, 0.15];
        let sorts = [Sort::Land, Sort::Land, Sort::Water];
        let shares = painting_shares(&[10.0, 5.0, 5.0], &sorts, caps);
        // Before the boost: grass 0.5667, dirt 0.2833, water 0.15.
        let unboosted = [0.566_666_7_f32, 0.283_333_3, 0.15];
        let mut so_far = 0.0;
        for (share, before) in shares.iter().zip(unboosted) {
            so_far += before;
            assert!((share - (before + before * (1.0 - so_far))).abs() < 1e-5);
        }
    }

    #[test]
    fn the_last_slider_keeps_its_share() {
        let shares = painting_shares(&[1.0, 1.0], &[Sort::Land, Sort::Land], [0.15; 2]);
        assert!((shares[0] - 0.75).abs() < 1e-6);
        assert!((shares[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn nothing_is_painted_with_every_slider_at_nought() {
        let shares = painting_shares(&[0.0, 0.0], &[Sort::Land, Sort::Water], [0.15; 2]);
        assert_eq!(shares, [0.0, 0.0]);
    }

    #[test]
    fn budgets_split_by_weight() {
        assert_eq!(variation_budgets(1000, 0.5, &[3.0, 1.0], false), [375, 125]);
        assert_eq!(variation_budgets(1000, 0.5, &[3.0, 1.0], true), [500, 0]);
    }
}
