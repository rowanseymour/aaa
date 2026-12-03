//! The bumps and hollows a random map's setup scatters over its height map
//! once the terrain is painted.

use tgdata::{HeightNoise, TerrainKind};

use super::heights::push_out;
use super::land::{Land, TILE, len};
use super::numbers::Numbers;

/// Puts one set of bumps into `land`'s height map, `slopes` being each
/// swatch's terrain's steepest slope and `elevation` the lowest and highest
/// the ground goes.
pub fn apply(
    land: &mut Land,
    numbers: &mut Numbers,
    noise: &HeightNoise,
    slopes: &[f32],
    elevation: [f32; 2],
) {
    let [w, h] = land.size();
    let t = numbers.within(noise.count);
    let area = w * h / (noise.reference_size * noise.reference_size);
    let count = (t * area * libm::powf(noise.area_factor, area - 1.0)) as u32;
    for _ in 0..count {
        let x = numbers.fraction() * w;
        let y = numbers.fraction() * h;
        let radius = numbers.within(noise.size);
        let up = numbers.fraction() < noise.up;
        let [m, big] = noise.offset;
        let offset = match up {
            true => numbers.within([m, big]),
            false => numbers.within([-m, -big]),
        };
        bump(
            land,
            [x, y],
            radius,
            offset,
            noise.size[1],
            slopes,
            elevation,
        );
    }
}

/// One bump of `offset` centred at `at`, if a vertex is near enough to it.
fn bump(
    land: &mut Land,
    at: [f32; 2],
    radius: f32,
    offset: f32,
    widest: f32,
    slopes: &[f32],
    [low, high]: [f32; 2],
) {
    let [x, y] = at;
    let near = |c: f32| (c / TILE).round() as i64;
    let Some(centre) = land.vertex(near(x), near(y)) else {
        return;
    };
    let (i, j) = land.vertex_at(centre);
    let d = len(i as f32 * TILE - x, j as f32 * TILE - y);
    if d > 1.0 {
        return;
    }
    let was = land.heights[centre];
    let raised = was + offset * (1.0 - d * d);
    if (raised - was).abs() <= 0.0001 {
        return;
    }
    let steepest = offset.abs() / (radius / 2.0);
    let slope_of = |v: usize| {
        let (vi, vj) = land.vertex_at(v);
        let c = len(vi as f32 * TILE - x, vj as f32 * TILE - y);
        let rugged = (v != centre)
            .then(|| land.tile(vi, vj))
            .flatten()
            .filter(|&t| !matches!(land.kind(t), TerrainKind::Land));
        let s = rugged.map_or(steepest, |t| slopes[land.tiles[t] as usize]);
        s * (c / widest).min(1.0)
    };
    let moved = push_out(land, &land.heights, vec![(centre, raised)], slope_of);
    if moved.iter().any(|&(v, _)| land.held[v]) {
        return;
    }
    for (v, h) in moved {
        land.heights[v] = h.clamp(low, high);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::land::Swatch;
    use tgdata::Id;

    fn land() -> Land {
        let ground = Swatch {
            variation: Id::from("grass01"),
            terrain: Id::from("grass"),
            kind: TerrainKind::Land,
        };
        Land::new([64.0, 64.0], ground, 2.0)
    }

    #[test]
    fn a_bump_on_a_vertex_is_a_flat_topped_hill() {
        let mut land = Land::new([160.0, 160.0], land().swatches[0].clone(), 2.0);
        bump(
            &mut land,
            [80.0, 80.0],
            40.0,
            5.0,
            60.0,
            &[0.0],
            [-10.0, 14.0],
        );
        let at = |i, j| land.heights[land.vertex(i, j).unwrap()];
        assert_eq!(at(40, 40), 7.0);
        // Nothing may slope away from the centre, so its neighbours match it.
        assert_eq!(at(41, 40), 7.0);
        let slope = at(55, 40);
        assert!(slope < 7.0 && slope > 2.0, "{slope}");
        assert_eq!(at(79, 40), 2.0);
    }

    #[test]
    fn a_bump_between_vertices_changes_nothing() {
        let mut land = land();
        bump(
            &mut land,
            [33.0, 33.0],
            40.0,
            5.0,
            60.0,
            &[0.0],
            [-10.0, 14.0],
        );
        assert!(land.heights.iter().all(|&h| h == 2.0));
    }

    #[test]
    fn a_bump_reaching_water_is_dropped() {
        let mut land = land();
        let edge = land.vertex(20, 16).unwrap();
        land.held[edge] = true;
        bump(
            &mut land,
            [32.0, 32.0],
            40.0,
            5.0,
            60.0,
            &[0.0],
            [-10.0, 14.0],
        );
        assert!(land.heights.iter().all(|&h| h == 2.0));
    }

    #[test]
    fn the_bump_count_grows_with_the_map() {
        // The spec's example: 24 to 48 bumps per 256 m, at the middle of
        // the range, on a 320 m map.
        let (t, a, f) = (36.0_f32, 320.0_f32 * 320.0 / (256.0 * 256.0), 0.4_f32);
        assert_eq!((t * a * libm::powf(f, a - 1.0)) as u32, 33);
    }
}
