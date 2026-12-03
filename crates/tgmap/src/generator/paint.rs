//! Painting a random map's terrain: each slider's blobs, micro-blobs or
//! streaks, in the setup's order, and the heights they shape.

use std::collections::HashMap;
use std::f32::consts::PI;

use tgdata::{Attach, BrushKind, Id, PaintedTerrain, RandomMapRules, TerrainBrush, TerrainKind};

use super::heap::Waiting;
use super::heights::{self, Pending};
use super::land::{AROUND, Land, TILE, len};
use super::numbers::Numbers;
use super::shares::{Sort, painting_shares, variation_budgets};

/// The fewest tiles a blob paints.
const LEAST_BLOB: i64 = 12;

/// Paints `brushes` at `values` (one each, as the settings settled them)
/// onto `land`, with terrains as `terrains` has them and water and
/// mountains held to `caps`.
pub fn paint(
    land: &mut Land,
    numbers: &mut Numbers,
    (brushes, values): (&[TerrainBrush], &[f32]),
    terrains: &HashMap<Id, PaintedTerrain>,
    caps: [f32; 2],
    rules: &RandomMapRules,
) {
    let elevation = rules.elevation;
    let sorts: Vec<Sort> = (brushes.iter())
        .map(|b| match terrains.get(&b.terrain).map(|t| t.kind) {
            Some(TerrainKind::Mountain { .. }) => Sort::Mountain,
            Some(TerrainKind::Water) => Sort::Water,
            _ => Sort::Land,
        })
        .collect();
    let shares = painting_shares(values, &sorts, caps);
    for (brush, share) in brushes.iter().zip(shares) {
        let Some(terrain) = terrains.get(&brush.terrain) else {
            continue;
        };
        let mut slider = Slider::new(land, brush, terrain, share);
        let mut painter = Painter {
            land: &mut *land,
            numbers: &mut *numbers,
            elevation,
        };
        match brush.kind {
            BrushKind::Blob => painter.blobs(&mut slider),
            BrushKind::Streak => painter.streaks(&mut slider),
        }
        heights::fill_water_areas(land, &slider.fills);
    }
}

/// A slider as it's painted.
struct Slider<'a> {
    brush: &'a TerrainBrush,
    terrain: &'a PaintedTerrain,
    /// Each of its terrain's variations' swatch, and its tiles to paint.
    swatches: Vec<u16>,
    budgets: Vec<i64>,
    /// Its tiles to paint in all, which it paints until it's spent.
    total: i64,
    /// Where each of its water blobs starts its water area's fill, and
    /// the area's number.
    fills: Vec<(usize, u8)>,
}

impl<'a> Slider<'a> {
    fn new(
        land: &mut Land,
        brush: &'a TerrainBrush,
        terrain: &'a PaintedTerrain,
        share: f32,
    ) -> Slider<'a> {
        let swatches = (terrain.variations.iter())
            .map(|(v, _)| land.swatch(v, &brush.terrain, terrain.kind))
            .collect();
        let weights: Vec<f32> = terrain.variations.iter().map(|(_, w)| *w).collect();
        let micro = brush.kind == BrushKind::Blob && micro_blobs(brush, terrain);
        let first_only = brush.first_variation_only || micro;
        let budgets = variation_budgets(land.tiles.len(), share, &weights, first_only);
        Slider {
            brush,
            terrain,
            swatches,
            total: budgets.iter().sum(),
            budgets,
            fills: Vec::new(),
        }
    }

    /// A variation, by what's left of each budget among `among`.
    fn pick(&self, numbers: &mut Numbers, among: std::ops::Range<usize>) -> usize {
        let left: i64 = self.budgets[among.clone()].iter().sum();
        let draw = i64::from(numbers.draw());
        let r = if left > 0 { draw % left } else { 0 };
        let mut sum = 0;
        for k in among.clone() {
            sum += self.budgets[k];
            if sum > r {
                return k;
            }
        }
        among.end.saturating_sub(1)
    }
}

/// Whether a blob brush scatters micro-blobs over its blobs.
fn micro_blobs(brush: &TerrainBrush, terrain: &PaintedTerrain) -> bool {
    brush.blob.micro.is_some() && terrain.variations.len() >= 2
}

struct Painter<'a> {
    land: &'a mut Land,
    numbers: &'a mut Numbers,
    elevation: [f32; 2],
}

/// A blob to grow.
struct Blob {
    swatch: u16,
    centre: [f32; 2],
    radius: f32,
    bias: [f32; 2],
    tiles: i64,
}

impl Painter<'_> {
    /// A blob slider's blobs, put down only once all are painted.
    fn blobs(&mut self, slider: &mut Slider) {
        let brush = slider.brush;
        let shape = &brush.blob;
        let micro = micro_blobs(brush, slider.terrain)
            .then_some(shape.micro)
            .flatten();
        let before = self.land.tiles.clone();
        let mut laid: Vec<Option<u16>> = vec![None; before.len()];
        let mut pending = Pending::default();
        let mut stamps = Stamps::new(before.len());
        while slider.total > 0 {
            let k = match micro {
                Some(_) => 0,
                None => slider.pick(self.numbers, 0..slider.budgets.len()),
            };
            let radius = self.numbers.within(shape.size);
            let range = if brush.attach_range >= 0.0 {
                brush.attach_range
            } else {
                radius
            };
            let centre = self.start(&brush.attach, range);
            let bias = shape.bias.unwrap_or_else(|| self.numbers.direction());
            let blob = Blob {
                swatch: slider.swatches[k],
                centre,
                radius,
                bias,
                tiles: blob_tiles(radius, slider.budgets[k]),
            };
            let grown = self.grow(&blob, brush, &before, &mut stamps);
            slider.budgets[k] -= blob.tiles;
            slider.total -= blob.tiles;
            if self.lay(&grown, blob.swatch, &mut laid, slider) {
                self.shape(&mut pending, slider, &grown, radius, &before);
            }
            let Some(micro) = micro else {
                continue;
            };
            let spread = (blob.tiles as f32 * TILE * TILE / PI).sqrt();
            let ratio = self.numbers.within(micro.ratio);
            let m = (ratio * blob.tiles as f32) as i64;
            let others: f32 = slider.terrain.variations[1..].iter().map(|(_, w)| w).sum();
            for (k, (_, w)) in slider.terrain.variations.iter().enumerate().skip(1) {
                slider.budgets[k] = match others > 0.0 {
                    true => (m as f32 * w / others) as i64,
                    false => 0,
                };
            }
            while slider.budgets[1..].iter().sum::<i64>() > 0 {
                let k = slider.pick(self.numbers, 1..slider.budgets.len());
                let radius = self.numbers.within(micro.size);
                let [cx, cy] = centre;
                let x = cx + (2.0 * self.numbers.fraction() - 1.0) * spread;
                let y = cy + (2.0 * self.numbers.fraction() - 1.0) * spread;
                let bias = shape.bias.unwrap_or_else(|| self.numbers.direction());
                let blob = Blob {
                    swatch: slider.swatches[k],
                    centre: self.clamped([x, y]),
                    radius,
                    bias,
                    tiles: blob_tiles(radius, slider.budgets[k]),
                };
                let grown = self.grow(&blob, brush, &before, &mut stamps);
                slider.budgets[k] -= blob.tiles;
                let laid_down = self.lay(&grown, blob.swatch, &mut laid, slider);
                if laid_down && micro.affect_height {
                    self.shape(&mut pending, slider, &grown, radius, &before);
                }
            }
        }
        for (tile, swatch) in laid.into_iter().enumerate() {
            if let Some(swatch) = swatch {
                self.land.tiles[tile] = swatch;
            }
        }
        if !matches!(slider.terrain.kind, TerrainKind::Land) {
            heights::ease(self.land, pending, slider.terrain.max_slope);
        }
    }

    /// Marks a blob's tiles to be laid once the slider is done, unless
    /// it's water and every water area is in use; whether it was.
    fn lay(
        &self,
        grown: &[usize],
        swatch: u16,
        laid: &mut [Option<u16>],
        slider: &mut Slider,
    ) -> bool {
        if slider.terrain.kind == TerrainKind::Water {
            match heights::water_area(self.land, grown) {
                Some(fill) => slider.fills.push(fill),
                None => return false,
            }
        }
        for &tile in grown {
            laid[tile] = Some(swatch);
        }
        true
    }

    /// What a mountain or water blob does to the mountain height map.
    fn shape(
        &self,
        pending: &mut Pending,
        slider: &Slider,
        grown: &[usize],
        radius: f32,
        before: &[u16],
    ) {
        let terrain = slider.terrain;
        let peak = match terrain.kind {
            TerrainKind::Land => return,
            TerrainKind::Mountain { .. } => terrain.max_slope * radius,
            TerrainKind::Water => -terrain.max_depth,
        };
        let was = |tile: usize| self.land.swatches[before[tile] as usize].kind;
        let opposite = |tile: usize| {
            matches!(
                (terrain.kind, was(tile)),
                (TerrainKind::Mountain { .. }, TerrainKind::Water)
                    | (TerrainKind::Water, TerrainKind::Mountain { .. })
            )
        };
        heights::blob(self.land, pending, grown, peak, opposite, self.elevation);
    }

    /// Grows a blob a tile at a time from its centre, cheapest first; the
    /// tiles it painted, in order.
    fn grow(
        &mut self,
        blob: &Blob,
        brush: &TerrainBrush,
        before: &[u16],
        stamps: &mut Stamps,
    ) -> Vec<usize> {
        let shape = &brush.blob;
        let Some(first) = self.land.tile_at(blob.centre) else {
            return Vec::new();
        };
        stamps.next();
        let steps = (blob.radius / 2.0).ceil().max(0.0) as usize;
        let mut stage = 0.0_f32;
        let mut next_stage = steps + 1;
        let mut waiting = Waiting::default();
        let mut painted = Vec::new();
        let cost = |me: &mut Painter, tile: usize, stage: f32, stamps: &Stamps| {
            10.0 * stage - me.score(blob, shape, tile, before, stamps)
        };
        stamps.reach(first);
        let c = cost(self, first, stage, stamps);
        waiting.push(c, first);
        while let Some(tile) = waiting.pop() {
            if shape.fuzzy != 0.0 {
                // Taken off, it's scored again, for nothing but the draw.
                self.numbers.draw();
            }
            stamps.paint(tile);
            painted.push(tile);
            if painted.len() as i64 >= blob.tiles {
                break;
            }
            if painted.len() == next_stage {
                stage += 1.0;
                next_stage += 5 * steps + 2;
            }
            let (i, j) = (
                (tile % self.land.cols) as i64,
                (tile / self.land.cols) as i64,
            );
            for (di, dj) in AROUND {
                let Some(near) = self.land.tile(i + di, j + dj) else {
                    continue;
                };
                if stamps.reached(near) {
                    continue;
                }
                stamps.reach(near);
                let c = cost(self, near, stage, stamps);
                if !waiting.push(c, near) {
                    return painted;
                }
            }
        }
        painted
    }

    /// How much a blob wants a tile, higher wanted more.
    fn score(
        &mut self,
        blob: &Blob,
        shape: &tgdata::BlobShape,
        tile: usize,
        before: &[u16],
        stamps: &Stamps,
    ) -> f32 {
        let mut score = 0.0;
        if shape.consistency != 0.0 {
            let (i, j) = (
                (tile % self.land.cols) as i64,
                (tile / self.land.cols) as i64,
            );
            let same = (AROUND.iter())
                .filter_map(|(di, dj)| self.land.tile(i + di, j + dj))
                .filter(|&t| stamps.painted(t) || before[t] == blob.swatch)
                .count();
            score += shape.consistency * same as f32 / 8.0;
        }
        if shape.fuzzy != 0.0 {
            score += shape.fuzzy * self.numbers.fraction();
        }
        let [cx, cy] = blob.centre;
        let [tx, ty] = self.land.centre(tile);
        let d = [tx - cx, ty - cy];
        let length = len(d[0], d[1]);
        if shape.bias_factor != 0.0 && length > 0.0 {
            let along = (d[0] * blob.bias[0] + d[1] * blob.bias[1]) / length;
            score += shape.bias_factor * along.abs();
        }
        if shape.proximity != 0.0 {
            score -= shape.proximity * length / (1.5 * blob.radius);
        }
        score
    }

    /// A streak slider's strokes, each streak put down as it's painted.
    fn streaks(&mut self, slider: &mut Slider) {
        let brush = slider.brush;
        let shape = brush.streak;
        let range = match brush.attach_range >= 0.0 {
            true => brush.attach_range,
            false => (shape.width[1] - shape.width[0]) / 2.0,
        };
        let peak_of = |width: f32| match slider.terrain.kind {
            TerrainKind::Land => None,
            TerrainKind::Mountain { .. } => Some(slider.terrain.max_slope * width / 2.0),
            TerrainKind::Water => Some(-slider.terrain.max_slope * width / 2.0),
        };
        while slider.total > 0 {
            let k = slider.pick(self.numbers, 0..slider.budgets.len());
            let swatch = slider.swatches[k];
            let start = self.start(&brush.attach, range);
            let [low, high] = shape.count;
            let count = low + (self.numbers.fraction() * (high - low) as f32) as i32;
            let mut direction = [
                2.0 * self.numbers.fraction() - 1.0,
                2.0 * self.numbers.fraction() - 1.0,
            ];
            let length = len(direction[0], direction[1]);
            direction = match length > 0.0001 {
                true => direction.map(|c| c / length),
                false => [0.0, 0.0],
            };
            let first = direction;
            let mut at = start;
            let mut bounces = 0;
            let mut carried = 0.0_f32;
            let mut ridge = heights::Ridge::default();
            for streak in 0..count.max(0) {
                if slider.budgets[k] < 1 || bounces >= 2 {
                    break;
                }
                let width = self.numbers.within(shape.width);
                let length = self.numbers.within(shape.length);
                let [w, h] = self.land.size();
                let wanted = [at[0] + direction[0] * length, at[1] + direction[1] * length];
                let end = [wanted[0].clamp(0.0, w), wanted[1].clamp(0.0, h)];
                let run = len(end[0] - at[0], end[1] - at[1]);
                self.stroke(at, end, width / 2.0, swatch);
                if let Some(peak) = peak_of(width) {
                    heights::streak_points(
                        self.land,
                        at,
                        end,
                        peak,
                        slider.terrain,
                        self.elevation,
                        &mut ridge,
                    );
                }
                let cap = if streak == 0 {
                    PI * (width / 2.0) * (width / 2.0)
                } else {
                    0.0
                };
                let painted = (cap + run * width) / (TILE * TILE) + carried;
                let whole = painted.trunc();
                carried = painted - whole;
                slider.budgets[k] -= whole as i64;
                slider.total -= whole as i64;
                if length - run > 0.0001 {
                    at = start;
                    direction = first.map(|c| -c);
                    bounces += 1;
                } else {
                    at = end;
                    let turn = self.numbers.within(shape.angle).to_radians();
                    let (sin, cos) = (libm::sinf(turn), libm::cosf(turn));
                    let [x, y] = direction;
                    direction = [x * cos + y * sin, -x * sin + y * cos];
                }
            }
            if !ridge.is_empty() {
                heights::spread(self.land, &ridge, slider.terrain.max_slope, self.elevation);
            }
        }
    }

    /// Paints discs of `radius` along a segment: at its start, every
    /// `radius` (or metre) along it, and at its end.
    fn stroke(&mut self, from: [f32; 2], to: [f32; 2], radius: f32, swatch: u16) {
        let length = len(to[0] - from[0], to[1] - from[1]);
        let step = radius.max(1.0);
        let mut along = 0.0;
        loop {
            let t = if length > 0.0 {
                (along / length).min(1.0)
            } else {
                1.0
            };
            let at = [
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            ];
            self.disc(at, radius, swatch);
            if along >= length {
                break;
            }
            along = (along + step).min(length);
        }
    }

    /// Paints the tiles whose centres are within `radius` of `at`.
    fn disc(&mut self, [x, y]: [f32; 2], radius: f32, swatch: u16) {
        let low = |c: f32| ((c - radius) / TILE).floor() as i64;
        let high = |c: f32| ((c + radius) / TILE).ceil() as i64;
        for j in low(y)..=high(y) {
            for i in low(x)..=high(x) {
                let Some(tile) = self.land.tile(i, j) else {
                    continue;
                };
                let [cx, cy] = self.land.centre(tile);
                if len(cx - x, cy - y) <= radius {
                    self.land.tiles[tile] = swatch;
                }
            }
        }
    }

    /// Where a blob or stroke starts, by its `attach` places, `range`
    /// from the edge or centre.
    fn start(&mut self, attach: &[Attach], range: f32) -> [f32; 2] {
        let mut place = match attach {
            [] => Attach::Anywhere,
            [one] => *one,
            many => many[self.numbers.pick(many.len())],
        };
        let u = self.numbers.fraction();
        let v = self.numbers.fraction();
        if place == Attach::Random {
            place = Attach::PLACES[self.numbers.pick(Attach::PLACES.len())];
        }
        let [w, h] = self.land.size();
        let d = 2.0 * range;
        let at = match place {
            Attach::Anywhere | Attach::Random => [w * u, h * v],
            Attach::SouthWest => [d * u, d * v],
            Attach::West => [d * u, h * v],
            Attach::NorthWest => [d, h - d * v],
            Attach::North => [w * u, h - d * v],
            Attach::NorthEast => [w - d * u, h - d * v],
            Attach::East => [w - d * u, h * v],
            Attach::SouthEast => [w - d * u, d * v],
            Attach::South => [w * u, d * v],
            Attach::Centre => [w / 2.0 - range + d * u, h / 2.0 - range + d * v],
        };
        self.clamped(at)
    }

    /// A point held just inside the map.
    fn clamped(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [w, h] = self.land.size();
        [x.clamp(0.0001, w - 0.0001), y.clamp(0.0001, h - 0.0001)]
    }
}

/// The tiles a blob of `radius` paints, with `left` of its variation's
/// budget.
fn blob_tiles(radius: f32, left: i64) -> i64 {
    let tiles = ((PI * radius * radius / (TILE * TILE)) as i64).max(LEAST_BLOB);
    if left > LEAST_BLOB {
        tiles.min(left)
    } else {
        tiles
    }
}

/// Which tiles the blob being grown has reached and painted, without
/// clearing a map's worth for each blob.
struct Stamps {
    reached: Vec<u32>,
    painted: Vec<u32>,
    now: u32,
}

impl Stamps {
    fn new(tiles: usize) -> Stamps {
        Stamps {
            reached: vec![0; tiles],
            painted: vec![0; tiles],
            now: 0,
        }
    }

    fn next(&mut self) {
        self.now += 1;
    }

    fn reach(&mut self, tile: usize) {
        self.reached[tile] = self.now;
    }

    fn reached(&self, tile: usize) -> bool {
        self.reached[tile] == self.now
    }

    fn paint(&mut self, tile: usize) {
        self.painted[tile] = self.now;
    }

    fn painted(&self, tile: usize) -> bool {
        self.painted[tile] == self.now
    }
}
