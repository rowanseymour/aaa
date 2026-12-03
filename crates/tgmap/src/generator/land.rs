//! The ground a random map is generated on: its tiles' terrain, its two
//! height maps and its water areas, before anything stands on it.

use tgdata::{Id, TerrainKind};

/// The side of a tile, in metres.
pub const TILE: f32 = tgck::map::CELL_SIZE;

/// The variations a random map's tiles can hold.
#[derive(Debug, Clone, PartialEq)]
pub struct Swatch {
    pub variation: Id,
    pub terrain: Id,
    pub kind: TerrainKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Land {
    /// Tiles across and up: x grows east, y north.
    pub cols: usize,
    pub rows: usize,
    /// What the tiles can hold.
    pub swatches: Vec<Swatch>,
    /// Each tile's swatch, row by row from the south.
    pub tiles: Vec<u16>,
    /// The height map and the mountain height map, by vertex, a vertex at
    /// each tile corner, row by row from the south.
    pub heights: Vec<f32>,
    pub mountain: Vec<f32>,
    /// Each tile's water area, counting from 1; 0 for none.
    pub water: Vec<u8>,
    /// The vertices the height noise can't move, around water areas.
    pub held: Vec<bool>,
}

impl Land {
    /// A map `size` metres across and up, each rounded up to a whole metre,
    /// covered in `ground` and flat at `height`.
    pub fn new(size: [f32; 2], ground: Swatch, height: f32) -> Land {
        let [cols, rows] = size.map(|s| (s.max(0.0).ceil() / TILE) as usize);
        let vertices = (cols + 1) * (rows + 1);
        Land {
            cols,
            rows,
            swatches: vec![ground],
            tiles: vec![0; cols * rows],
            heights: vec![height; vertices],
            mountain: vec![0.0; vertices],
            water: vec![0; cols * rows],
            held: vec![false; vertices],
        }
    }

    /// The map's size in metres.
    pub fn size(&self) -> [f32; 2] {
        [self.cols as f32 * TILE, self.rows as f32 * TILE]
    }

    /// The swatch for `variation` of `terrain`, added if it's new.
    pub fn swatch(&mut self, variation: &Id, terrain: &Id, kind: TerrainKind) -> u16 {
        let found = (self.swatches.iter()).position(|s| s.variation == *variation);
        let index = found.unwrap_or_else(|| {
            self.swatches.push(Swatch {
                variation: variation.clone(),
                terrain: terrain.clone(),
                kind,
            });
            self.swatches.len() - 1
        });
        index as u16
    }

    pub fn kind(&self, tile: usize) -> TerrainKind {
        self.swatches[self.tiles[tile] as usize].kind
    }

    /// The tile at column `i` and row `j`, if that's on the map.
    pub fn tile(&self, i: i64, j: i64) -> Option<usize> {
        let on = (0..self.cols as i64).contains(&i) && (0..self.rows as i64).contains(&j);
        on.then(|| j as usize * self.cols + i as usize)
    }

    /// The tile under a point, if that's on the map.
    pub fn tile_at(&self, [x, y]: [f32; 2]) -> Option<usize> {
        self.tile((x / TILE).floor() as i64, (y / TILE).floor() as i64)
    }

    /// A tile's centre, in metres.
    pub fn centre(&self, tile: usize) -> [f32; 2] {
        let (i, j) = (tile % self.cols, tile / self.cols);
        [(i as f32 + 0.5) * TILE, (j as f32 + 0.5) * TILE]
    }

    /// Vertices across.
    pub fn vertex_cols(&self) -> usize {
        self.cols + 1
    }

    /// The vertex at column `i` and row `j`, if that's on the grid.
    pub fn vertex(&self, i: i64, j: i64) -> Option<usize> {
        let on = (0..=self.cols as i64).contains(&i) && (0..=self.rows as i64).contains(&j);
        on.then(|| j as usize * self.vertex_cols() + i as usize)
    }

    /// A vertex's column and row.
    pub fn vertex_at(&self, vertex: usize) -> (i64, i64) {
        let cols = self.vertex_cols();
        ((vertex % cols) as i64, (vertex / cols) as i64)
    }

    /// A tile's corner vertices.
    pub fn corners(&self, tile: usize) -> [usize; 4] {
        let (i, j) = (tile % self.cols, tile / self.cols);
        let cols = self.vertex_cols();
        let lower = j * cols + i;
        [lower, lower + 1, lower + cols, lower + cols + 1]
    }
}

/// Neighbouring tiles' or vertices' offsets, in the order the generator
/// looks at them.
pub const AROUND: [(i64, i64); 8] = [
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
    (1, 0),
    (1, -1),
    (0, -1),
];

/// A vector's length, worked out the same on every machine.
pub fn len(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}
