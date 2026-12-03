//! Where the effects along the water's edge go, as the random maps spec's
//! shore effects describe: the shoreline traced tile by tile, joined into
//! lines, and effects spaced along each line in turn.

use std::collections::HashMap;

use tgdata::{Id, TerrainKind};

use super::Inputs;
use super::land::Land;
use crate::Ground;

/// An effect to create on the shore, in the order they're created.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub template: Id,
    pub at: [f32; 2],
    /// Towards the water, which it's turned to face once created.
    pub facing: [f32; 2],
}

/// Closer than this counts as nothing.
const HAIR: f64 = 0.0001;
/// Crossings closer than this make no segment.
const NEAR: f64 = 1.0 / 64.0;
/// The scales ends are joined at, finest first.
const SCALES: [f64; 7] = [64.0, 32.0, 16.0, 8.0, 4.0, 2.0, 1.0];
/// The neighbours looked at for a water terrain, in order.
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

type Point = [f64; 2];

/// Every effect along the shores of `land`'s water, in order.
pub fn effects(land: &Land, ground: &Ground, inputs: &Inputs) -> Vec<Effect> {
    let tile = f64::from(inputs.rules.tile);
    let water = |i: i64, j: i64| -> Option<&Id> {
        let (cols, rows) = (land.cols as i64, land.rows as i64);
        if !(0..cols).contains(&i) || !(0..rows).contains(&j) {
            return None;
        }
        let swatch = &land.swatches[land.tiles[(j * cols + i) as usize] as usize];
        (swatch.kind == TerrainKind::Water).then_some(&swatch.terrain)
    };
    let shipping = |i: i64, j: i64| {
        water(i, j).is_some_and(|t| inputs.terrains.get(t).is_some_and(|p| p.water))
    };
    let mut segments = Vec::new();
    for j in 0..land.rows as i64 {
        for i in 0..land.cols as i64 {
            let shore = shipping(i, j) || AROUND.iter().any(|(di, dj)| shipping(i + di, j + dj));
            if shore {
                trace(ground, [i, j], tile, &mut segments);
            }
        }
    }
    let lines = lines(&segments);
    let mut out = Vec::new();
    for (points, height) in lines {
        let normals = normals(&points, ground, tile, height);
        walk(&points, &normals, tile, &water, inputs, &mut out);
    }
    out
}

/// A piece of the shoreline, at its tile's water level.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    ends: [Point; 2],
    height: f64,
}

/// Adds the pieces of shoreline in tile `[i, j]` to `segments`.
fn trace(ground: &Ground, [i, j]: [i64; 2], tile: f64, segments: &mut Vec<Segment>) {
    let whole = tile.trunc();
    let cell = f64::from(1_u32 << tgck::map::RESOLUTION_BITS) * 0.5;
    let n = (tile / cell).floor().max(1.0) as i64;
    let (x0, y0) = (i as f64 * whole, j as f64 * whole);
    let centre = [(x0 + whole / 2.0) as f32, (y0 + whole / 2.0) as f32];
    let level = f64::from(ground.map_height_at(centre)) - 0.5;
    let point = |a: i64, b: i64| -> (Point, f64) {
        let at = [
            x0 + whole * a as f64 / n as f64,
            y0 + whole * b as f64 / n as f64,
        ];
        let height = ground.height_at([at[0] as f32, at[1] as f32]);
        (at, f64::from(height))
    };
    for b in 0..n {
        for a in 0..n {
            let (pa, pb, pc, pd) = (
                point(a, b),
                point(a + 1, b),
                point(a, b + 1),
                point(a + 1, b + 1),
            );
            for triangle in [[pa, pb, pc], [pd, pc, pb]] {
                if let Some(ends) = crossing(triangle, level) {
                    segments.push(Segment {
                        ends,
                        height: level,
                    });
                }
            }
        }
    }
}

/// Where the ground of a triangle crosses `level`, as a segment.
fn crossing(triangle: [(Point, f64); 3], level: f64) -> Option<[Point; 2]> {
    let mut found = Vec::with_capacity(3);
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        let ((pa, ha), (pb, hb)) = (triangle[a], triangle[b]);
        let rise = hb - ha;
        if rise.abs() <= HAIR {
            continue;
        }
        let f = (level - ha) / rise;
        if f <= -HAIR || f >= 1.0 + HAIR {
            continue;
        }
        let f = f.clamp(0.0, 1.0);
        found.push([pa[0] + f * (pb[0] - pa[0]), pa[1] + f * (pb[1] - pa[1])]);
    }
    let apart = |a: Point, b: Point| distance(a, b) >= NEAR;
    match found[..] {
        [c1, c2] => apart(c1, c2).then_some([c1, c2]),
        [c1, c2, _] if apart(c1, c2) => Some([c1, c2]),
        [c1, c2, c3] if apart(c2, c3) => Some([c1, c3]),
        _ => None,
    }
}

fn distance(a: Point, b: Point) -> f64 {
    libm::hypot(b[0] - a[0], b[1] - a[1])
}

/// An end's spot at a scale.
fn spot(at: Point, scale: f64) -> (i64, i64) {
    (
        (at[0] * scale).round() as i64,
        (at[1] * scale).round() as i64,
    )
}

/// The end at the other end of end `e`'s segment.
fn other(e: usize) -> usize {
    e ^ 1
}

/// The segments joined end to end, as lines of points, each with its
/// segments' level.
fn lines(segments: &[Segment]) -> Vec<(Vec<Point>, f64)> {
    let end = |e: usize| segments[e / 2].ends[e % 2];
    let ends = segments.len() * 2;
    let mut dropped = vec![false; segments.len()];
    // Duplicates.
    let mut remembered: HashMap<(i64, i64), usize> = HashMap::new();
    for e in 0..ends {
        if dropped[e / 2] {
            continue;
        }
        let at = spot(end(e), 64.0);
        let Some(&r) = remembered.get(&at) else {
            remembered.insert(at, e);
            continue;
        };
        let same = r == other(e) || spot(end(other(e)), 64.0) == spot(end(other(r)), 64.0);
        if same {
            dropped[e / 2] = true;
            forget(&mut remembered, other(e));
        }
    }
    // Joining.
    let mut joined: Vec<Option<usize>> = vec![None; ends];
    for scale in SCALES {
        let mut remembered: HashMap<(i64, i64), usize> = HashMap::new();
        let mut checked = false;
        for e in 0..ends {
            if dropped[e / 2] || joined[e].is_some() {
                continue;
            }
            checked = true;
            let at = spot(end(e), scale);
            match remembered.get(&at).copied() {
                Some(r) if joined[r].is_none() => {
                    joined[r] = Some(e);
                    joined[e] = Some(r);
                }
                Some(_) => {
                    dropped[e / 2] = true;
                    let o = other(e);
                    if let Some(p) = joined[o].take() {
                        joined[p] = None;
                    }
                    forget(&mut remembered, o);
                }
                None => _ = remembered.insert(at, e),
            }
        }
        if !checked {
            break;
        }
    }
    // Lines.
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    for first in 0..ends {
        if dropped[first / 2] || used[first / 2] {
            continue;
        }
        let mut begin = first;
        let mut seen = vec![false; segments.len()];
        seen[first / 2] = true;
        while let Some(j) = joined[begin] {
            let back = other(j);
            if back == first || seen[back / 2] {
                begin = first;
                break;
            }
            seen[back / 2] = true;
            begin = back;
        }
        let mut points = vec![end(begin)];
        let mut at = begin;
        loop {
            used[at / 2] = true;
            let far = other(at);
            points.push(end(far));
            match joined[far] {
                Some(next) if !used[next / 2] && !dropped[next / 2] => at = next,
                _ => break,
            }
        }
        out.push((points, segments[first / 2].height));
    }
    out
}

/// Takes `e` out of `remembered`, if it's there.
fn forget(remembered: &mut HashMap<(i64, i64), usize>, e: usize) {
    remembered.retain(|_, r| *r != e);
}

/// `v` at length 1, or nothing for one too short to have a direction.
fn unit(v: Point) -> Point {
    let length = libm::hypot(v[0], v[1]);
    match length < HAIR {
        true => [0.0, 0.0],
        false => [v[0] / length, v[1] / length],
    }
}

/// Each point's direction across the line, all towards the water.
fn normals(points: &[Point], ground: &Ground, tile: f64, height: f64) -> Vec<Point> {
    let m = points.len();
    let towards = |a: Point, b: Point| unit([b[0] - a[0], b[1] - a[1]]);
    let mut normals: Vec<Point> = match m {
        2 => {
            let d = towards(points[0], points[1]);
            vec![[d[1], -d[0]]; 2]
        }
        _ => (0..m)
            .map(|k| {
                let d1 = towards(points[(k + m - 1) % m], points[k]);
                let d2 = towards(points[k], points[(k + 1) % m]);
                let n = unit([(d1[1] + d2[1]) / 2.0, -(d1[0] + d2[0]) / 2.0]);
                match n == [0.0, 0.0] {
                    true => d1,
                    false => n,
                }
            })
            .collect(),
    };
    let reach = tile * std::f64::consts::SQRT_2 / 2.0;
    let votes: i64 = (points.iter().zip(&normals))
        .map(|(p, n)| {
            let at = [(p[0] + n[0] * reach) as f32, (p[1] + n[1] * reach) as f32];
            match f64::from(ground.height_at(at)) <= height {
                true => -1,
                false => 1,
            }
        })
        .sum();
    if votes > 0 {
        for n in &mut normals {
            *n = [-n[0], -n[1]];
        }
    }
    normals
}

/// Spaces effects along a line as if it were closed, adding them to `out`.
fn walk<'t>(
    points: &[Point],
    normals: &[Point],
    tile: f64,
    water: &impl Fn(i64, i64) -> Option<&'t Id>,
    inputs: &Inputs,
    out: &mut Vec<Effect>,
) {
    let m = points.len();
    let mut remaining = 0.0;
    let (mut effect, mut spacing, mut offset): (Option<&Id>, f64, f64) = (None, 2.0, 2.0);
    let mut last: Option<&Id> = None;
    for k in 0..m {
        let before = (k + m - 1) % m;
        let (a, b) = (points[before], points[k]);
        let length = distance(a, b);
        if length > 2.0 * tile {
            continue;
        }
        if remaining >= length {
            remaining -= length;
            continue;
        }
        let mut along = remaining;
        let mut placed = along;
        while along < length {
            let f = along / length;
            let at = [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])];
            let (i, j) = ((at[0] / tile).floor() as i64, (at[1] / tile).floor() as i64);
            let found =
                water(i, j).or_else(|| (AROUND.iter()).find_map(|(di, dj)| water(i + di, j + dj)));
            if let Some(terrain) = found
                && last != Some(terrain)
            {
                last = Some(terrain);
                if let Some(painted) = inputs.terrains.get(terrain) {
                    effect = painted.shore_effect.as_ref();
                    spacing = f64::from(painted.shore_spacing);
                    offset = f64::from(painted.shore_offset);
                }
            }
            if let Some(template) = effect {
                let (n0, n1) = (normals[before], normals[k]);
                let blend = unit([(1.0 - f) * n0[0] + f * n1[0], (1.0 - f) * n0[1] + f * n1[1]]);
                out.push(Effect {
                    template: template.clone(),
                    at: [
                        (at[0] + blend[0] * offset) as f32,
                        (at[1] + blend[1] * offset) as f32,
                    ],
                    facing: [blend[0] as f32, blend[1] as f32],
                });
            }
            placed = along;
            along += spacing;
        }
        remaining = spacing - (length - placed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(a: Point, b: Point) -> Segment {
        Segment {
            ends: [a, b],
            height: 0.0,
        }
    }

    #[test]
    fn a_triangle_crossing_its_level_gives_a_segment() {
        let triangle = [([0.0, 0.0], 0.0), ([1.0, 0.0], 2.0), ([0.0, 1.0], 2.0)];
        let ends = crossing(triangle, 1.0).unwrap();
        assert_eq!(ends, [[0.5, 0.0], [0.0, 0.5]]);
        assert_eq!(crossing(triangle, 3.0), None);
    }

    #[test]
    fn segments_end_to_end_join_into_one_line_and_duplicates_drop() {
        let segments = [
            segment([1.0, 0.0], [2.0, 0.0]),
            segment([0.0, 0.0], [1.0, 0.0]),
            // The same piece again, the other way round.
            segment([2.0, 0.0], [1.0, 0.0]),
            segment([2.0, 0.0], [3.0, 0.0]),
        ];
        let lines = lines(&segments);
        assert_eq!(lines.len(), 1);
        let xs: Vec<f64> = lines[0].0.iter().map(|p| p[0]).collect();
        // Begins at the unjoined end found walking back from the first.
        assert_eq!(xs, [0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn a_closed_shoreline_is_a_loop_back_to_its_start() {
        let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let segments: Vec<Segment> = (0..4)
            .map(|k| segment(corners[k], corners[(k + 1) % 4]))
            .collect();
        let lines = lines(&segments);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].0.len(), 5);
        assert_eq!(lines[0].0[0], lines[0].0[4]);
    }
}
