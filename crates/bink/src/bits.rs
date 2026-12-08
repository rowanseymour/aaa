//! Little-endian bit reading: each byte's lowest bit comes first.

use crate::tables::{TREE_CODES, TREE_LENGTHS};

pub struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn len(&self) -> usize {
        self.data.len() * 8
    }

    pub fn left(&self) -> isize {
        self.len() as isize - self.pos as isize
    }

    /// The next 32 bits without consuming them, as zeros past the end.
    fn peek32(&self) -> u32 {
        let byte = self.pos / 8;
        if let Some(window) = self.data.get(byte..byte + 8) {
            return (u64::from_le_bytes(window.try_into().unwrap()) >> (self.pos % 8)) as u32;
        }
        let mut window = [0u8; 8];
        if byte < self.data.len() {
            let n = (self.data.len() - byte).min(8);
            window[..n].copy_from_slice(&self.data[byte..byte + n]);
        }
        (u64::from_le_bytes(window) >> (self.pos % 8)) as u32
    }

    /// Reads `n` bits (0 to 32); past the end reads as zeros.
    pub fn read(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let value = self.peek32() & (u32::MAX >> (32 - n));
        self.skip(n as usize);
        value
    }

    pub fn bit(&mut self) -> bool {
        self.read(1) != 0
    }

    /// Negates `magnitude` if it isn't zero and the sign bit that follows it is set.
    pub fn signed_after(&mut self, magnitude: i32) -> i32 {
        if magnitude != 0 && self.bit() {
            -magnitude
        } else {
            magnitude
        }
    }

    pub fn skip(&mut self, n: usize) {
        self.pos = (self.pos + n).min(self.len() + 32);
    }

    /// Skips to the next multiple of 32 bits.
    pub fn align32(&mut self) {
        let rem = self.pos % 32;
        if rem != 0 {
            self.skip(32 - rem);
        }
    }

    /// Reads one of the 16 symbols of a fixed Huffman tree.
    pub fn huffman(&mut self, tree: &Tree) -> u8 {
        let code = &TREES[tree.table as usize];
        let (symbol, len) = code.lookup[(self.peek32() & ((1 << code.bits) - 1)) as usize];
        self.skip(len as usize);
        tree.symbols[symbol as usize]
    }
}

/// One of the 16 fixed trees, picked by a block's data, and how its leaves map to symbols.
#[derive(Clone, Copy, Default)]
pub struct Tree {
    pub table: u8,
    pub symbols: [u8; 16],
}

impl Tree {
    pub fn read(bits: &mut Bits) -> Option<Tree> {
        if bits.left() < 4 {
            return None;
        }
        let mut tree = Tree {
            table: bits.read(4) as u8,
            symbols: std::array::from_fn(|i| i as u8),
        };
        if tree.table == 0 {
            return Some(tree);
        }
        if bits.bit() {
            // Listed symbols first, then the rest in order.
            let mut used = [false; 16];
            let mut len = bits.read(3) as usize;
            for i in 0..=len {
                tree.symbols[i] = bits.read(4) as u8;
                used[tree.symbols[i] as usize] = true;
            }
            for (i, &used) in used.iter().enumerate() {
                if len >= 15 {
                    break;
                }
                if !used {
                    len += 1;
                    tree.symbols[len] = i as u8;
                }
            }
        } else {
            // A merge sort of 0..16 steered by bits, in up to four passes.
            let passes = bits.read(2) as usize;
            let mut input: [u8; 16] = std::array::from_fn(|i| i as u8);
            let mut output = [0u8; 16];
            for pass in 0..=passes {
                let size = 1 << pass;
                for start in (0..16).step_by(size * 2) {
                    merge(
                        bits,
                        &mut output[start..start + size * 2],
                        &input[start..start + size * 2],
                    );
                }
                std::mem::swap(&mut input, &mut output);
            }
            tree.symbols = input;
        }
        Some(tree)
    }
}

fn merge(bits: &mut Bits, dst: &mut [u8], src: &[u8]) {
    let size = src.len() / 2;
    let (mut a, mut b) = (0, size);
    let mut out = 0;
    while a < size && b < size * 2 {
        if bits.bit() {
            dst[out] = src[b];
            b += 1;
        } else {
            dst[out] = src[a];
            a += 1;
        }
        out += 1;
    }
    for &v in src[a..size].iter().chain(&src[b..]) {
        dst[out] = v;
        out += 1;
    }
}

struct Code {
    bits: u32,
    /// Leaf and code length for each possible window of `bits` bits.
    lookup: Vec<(u8, u8)>,
}

static TREES: std::sync::LazyLock<Vec<Code>> = std::sync::LazyLock::new(|| {
    (0..16)
        .map(|t| {
            let bits = TREE_LENGTHS[t][15] as u32;
            let mut lookup = vec![(0, 0); 1 << bits];
            for leaf in 0..16 {
                let len = TREE_LENGTHS[t][leaf] as u32;
                let code = TREE_CODES[t][leaf] as usize;
                for high in 0..1 << (bits - len) {
                    lookup[code | (high << len)] = (leaf as u8, len as u8);
                }
            }
            Code { bits, lookup }
        })
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lowest_bits_first() {
        let mut bits = Bits::new(&[0b1010_0110, 0xff]);
        assert_eq!(bits.read(1), 0);
        assert_eq!(bits.read(3), 0b011);
        assert_eq!(bits.read(8), 0b1111_1010);
        assert_eq!(bits.left(), 4);
        assert_eq!(bits.read(8), 0b1111);
        assert_eq!(bits.left(), -4);
    }

    #[test]
    fn every_tree_is_complete() {
        for code in TREES.iter() {
            assert!(code.lookup.iter().all(|&(_, len)| len > 0));
        }
    }
}
