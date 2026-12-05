// Ported from FFmpeg's libavcodec/bink.c and binkdsp.c, Copyright (c) 2009
// Konstantin Shishkov and (C) 2011 Peter Ross, under the LGPL 2.1 or later
// (see the crate's README).

use crate::bits::{Bits, Tree};
use crate::tables::{INTER_QUANT, INTRA_QUANT, PATTERNS, SCAN};
use crate::{Error, Result, invalid};

/// A decoded picture: YUV 4:2:0, with an alpha plane if the video has one.
#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub y: Plane,
    pub u: Plane,
    pub v: Plane,
    pub a: Option<Plane>,
    /// Whether the samples span 0–255 rather than the 16–235 of video range.
    pub full_range: bool,
}

/// One plane of samples, padded out to whole 16x16 blocks.
#[derive(Debug, Clone)]
pub struct Plane {
    pub data: Vec<u8>,
    pub stride: usize,
    /// The visible size, within the padding.
    pub width: usize,
    pub height: usize,
}

impl Plane {
    fn new(width: usize, height: usize) -> Self {
        let stride = width.div_ceil(16) * 16;
        Plane {
            data: vec![0; stride * height.div_ceil(16) * 16],
            stride,
            width,
            height,
        }
    }

    /// The visible samples' rows.
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.data
            .chunks(self.stride)
            .take(self.height)
            .map(|row| &row[..self.width])
    }
}

impl Frame {
    fn new(width: u32, height: u32, alpha: bool, full_range: bool) -> Self {
        let (w, h) = (width as usize, height as usize);
        Frame {
            width,
            height,
            y: Plane::new(w, h),
            u: Plane::new(w.div_ceil(2), h.div_ceil(2)),
            v: Plane::new(w.div_ceil(2), h.div_ceil(2)),
            a: alpha.then(|| Plane::new(w, h)),
            full_range,
        }
    }

    fn plane_mut(&mut self, index: usize) -> &mut Plane {
        match index {
            0 => &mut self.y,
            1 => &mut self.u,
            2 => &mut self.v,
            _ => self.a.as_mut().unwrap(),
        }
    }

    fn plane(&self, index: usize) -> &Plane {
        match index {
            0 => &self.y,
            1 => &self.u,
            2 => &self.v,
            _ => self.a.as_ref().unwrap(),
        }
    }

    /// The picture as RGBA, 8 bits a channel, using BT.601's matrix.
    pub fn to_rgba(&self) -> Vec<u8> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = Vec::with_capacity(w * h * 4);
        for row in 0..h {
            for col in 0..w {
                let sample = |p: &Plane, x: usize, y: usize| p.data[y * p.stride + x] as f32;
                let mut y = sample(&self.y, col, row);
                let mut u = sample(&self.u, col / 2, row / 2) - 128.0;
                let mut v = sample(&self.v, col / 2, row / 2) - 128.0;
                if !self.full_range {
                    y = (y - 16.0) * (255.0 / 219.0);
                    u *= 255.0 / 224.0;
                    v *= 255.0 / 224.0;
                }
                let clamp = |x: f32| x.round().clamp(0.0, 255.0) as u8;
                out.push(clamp(y + 1.402 * v));
                out.push(clamp(y - 0.344_136 * u - 0.714_136 * v));
                out.push(clamp(y + 1.772 * u));
                out.push(
                    self.a
                        .as_ref()
                        .map_or(255, |a| a.data[row * a.stride + col]),
                );
            }
        }
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    BlockTypes,
    SubBlockTypes,
    Colors,
    Pattern,
    XOff,
    YOff,
    IntraDc,
    InterDc,
    Run,
}

const SOURCES: [Source; 9] = [
    Source::BlockTypes,
    Source::SubBlockTypes,
    Source::Colors,
    Source::Pattern,
    Source::XOff,
    Source::YOff,
    Source::IntraDc,
    Source::InterDc,
    Source::Run,
];

const SKIP: u8 = 0;
const SCALED: u8 = 1;
const MOTION: u8 = 2;
const RUN: u8 = 3;
const RESIDUE: u8 = 4;
const INTRA: u8 = 5;
const FILL: u8 = 6;
const INTER: u8 = 7;
const PATTERN: u8 = 8;
const RAW: u8 = 9;

/// One kind of value a plane's blocks draw on, decoded a row of blocks ahead.
#[derive(Clone, Default)]
struct Bundle {
    /// Bits holding how many values the next chunk has.
    len: u32,
    tree: Tree,
    data: Vec<i32>,
    /// Where the next chunk goes; `None` once a chunk of zero ends them.
    decoded: Option<usize>,
    /// The next value to hand out.
    read: usize,
}

impl Bundle {
    /// How many values to decode next, if it's time for another chunk.
    fn next_chunk(&mut self, bits: &mut Bits) -> Option<(usize, usize)> {
        let at = self.decoded.filter(|&at| at <= self.read)?;
        let count = bits.read(self.len) as usize;
        if count == 0 {
            self.decoded = None;
            return None;
        }
        Some((at, count))
    }

    fn check(&self, at: usize, count: usize, what: &str) -> Result<()> {
        if at + count > self.data.len() {
            return invalid(format!("too many {what}"));
        }
        Ok(())
    }

    fn next(&mut self) -> i32 {
        let value = self.data.get(self.read).copied().unwrap_or(0);
        self.read += 1;
        value
    }
}

pub struct VideoDecoder {
    revision: u8,
    width: u32,
    height: u32,
    has_alpha: bool,
    swap_planes: bool,
    bundles: [Bundle; 9],
    color_high: [Tree; 16],
    color_last: u8,
    last: Option<Frame>,
    frame: Option<Frame>,
}

impl VideoDecoder {
    pub fn new(revision: u8, width: u32, height: u32, has_alpha: bool) -> Result<Self> {
        if width == 0 || width > crate::MAX_WIDTH || height == 0 || height > crate::MAX_HEIGHT {
            return invalid(format!("size {width}x{height}"));
        }
        if !matches!(revision, b'c'..=b'k') {
            return Err(Error::Unsupported(format!(
                "video revision {:?}",
                revision as char
            )));
        }
        let blocks = (width as usize).div_ceil(8) * (height as usize).div_ceil(8);
        let mut bundles: [Bundle; 9] = Default::default();
        for (bundle, source) in bundles.iter_mut().zip(SOURCES) {
            // DC values take two bytes each of the same space.
            let per_block = if matches!(source, Source::IntraDc | Source::InterDc) {
                32
            } else {
                64
            };
            bundle.data = vec![0; blocks * per_block];
        }
        Ok(VideoDecoder {
            revision,
            width,
            height,
            has_alpha,
            swap_planes: revision >= b'h',
            bundles,
            color_high: [Tree::default(); 16],
            color_last: 0,
            last: None,
            frame: None,
        })
    }

    /// Decodes one frame's video packet. On an error the previous frame is
    /// kept as the reference for the next.
    pub fn decode(&mut self, packet: &[u8]) -> Result<&Frame> {
        let mut frame = self.frame.take().unwrap_or_else(|| {
            Frame::new(
                self.width,
                self.height,
                self.has_alpha,
                self.revision == b'k',
            )
        });
        let result = self.decode_into(&mut frame, packet);
        match result {
            Ok(()) => {
                self.frame = self.last.replace(frame);
                Ok(self.last.as_ref().unwrap())
            }
            Err(e) => {
                self.frame = Some(frame);
                Err(e)
            }
        }
    }

    fn decode_into(&mut self, frame: &mut Frame, packet: &[u8]) -> Result<()> {
        let mut bits = Bits::new(packet);
        if self.has_alpha {
            if self.revision >= b'i' {
                bits.skip(32);
            }
            self.decode_plane(frame, &mut bits, 3, false)?;
        }
        if self.revision >= b'i' {
            bits.skip(32);
        }
        for plane in 0..3 {
            let index = if plane == 0 || !self.swap_planes {
                plane
            } else {
                plane ^ 3
            };
            self.decode_plane(frame, &mut bits, index, plane != 0)?;
            if bits.position() >= bits.len() {
                break;
            }
        }
        Ok(())
    }

    fn bundle(&mut self, source: Source) -> &mut Bundle {
        &mut self.bundles[source as usize]
    }

    fn value(&mut self, source: Source) -> i32 {
        self.bundle(source).next()
    }

    fn init_lengths(&mut self, width: usize, bw: usize) {
        let width = width.div_ceil(8) * 8;
        let bits = |n: usize| (n + 511).ilog2() + 1;
        self.bundle(Source::BlockTypes).len = bits(width >> 3);
        self.bundle(Source::SubBlockTypes).len = bits(width >> 4);
        self.bundle(Source::Colors).len = bits(bw * 64);
        for source in [Source::IntraDc, Source::InterDc, Source::XOff, Source::YOff] {
            self.bundle(source).len = bits(width >> 3);
        }
        self.bundle(Source::Pattern).len = bits(bw << 3);
        self.bundle(Source::Run).len = bits(bw * 48);
    }

    fn read_bundle(&mut self, bits: &mut Bits, source: Source) -> Result<()> {
        if source == Source::Colors {
            for tree in &mut self.color_high {
                *tree = Tree::read(bits).ok_or(Error::Invalid("cut short".into()))?;
            }
            self.color_last = 0;
        }
        if !matches!(source, Source::IntraDc | Source::InterDc) {
            self.bundle(source).tree =
                Tree::read(bits).ok_or(Error::Invalid("cut short".into()))?;
        }
        let bundle = self.bundle(source);
        bundle.decoded = Some(0);
        bundle.read = 0;
        Ok(())
    }

    fn read_runs(&mut self, bits: &mut Bits) -> Result<()> {
        let b = self.bundle(Source::Run);
        let Some((at, count)) = b.next_chunk(bits) else {
            return Ok(());
        };
        b.check(at, count, "runs")?;
        if bits.left() < 1 {
            return invalid("cut short");
        }
        if bits.bit() {
            let v = bits.read(4) as i32;
            b.data[at..at + count].fill(v);
        } else {
            for i in 0..count {
                b.data[at + i] = bits.huffman(&b.tree) as i32;
            }
        }
        b.decoded = Some(at + count);
        Ok(())
    }

    fn read_motion_values(&mut self, bits: &mut Bits, source: Source) -> Result<()> {
        let b = self.bundle(source);
        let Some((at, count)) = b.next_chunk(bits) else {
            return Ok(());
        };
        b.check(at, count, "motion values")?;
        if bits.left() < 1 {
            return invalid("cut short");
        }
        if bits.bit() {
            let v = bits.read(4) as i32;
            let v = bits.signed_after(v);
            b.data[at..at + count].fill(v);
        } else {
            for i in 0..count {
                let v = bits.huffman(&b.tree) as i32;
                b.data[at + i] = bits.signed_after(v);
            }
        }
        b.decoded = Some(at + count);
        Ok(())
    }

    fn read_block_types(&mut self, bits: &mut Bits, source: Source) -> Result<()> {
        let revision = self.revision;
        let b = self.bundle(source);
        let Some((at, mut count)) = b.next_chunk(bits) else {
            return Ok(());
        };
        if revision == b'k' {
            count ^= 0xBB;
            if count == 0 {
                b.decoded = None;
                return Ok(());
            }
        }
        b.check(at, count, "block types")?;
        if bits.left() < 1 {
            return invalid("cut short");
        }
        let end = at + count;
        if bits.bit() {
            let v = bits.read(4) as i32;
            b.data[at..end].fill(v);
            b.decoded = Some(end);
            return Ok(());
        }
        let mut pos = at;
        let mut last = 0;
        while pos < end {
            let v = bits.huffman(&b.tree) as i32;
            if v < 12 {
                last = v;
                b.data[pos] = v;
                pos += 1;
            } else {
                let run = [4, 8, 12, 32][v as usize - 12];
                if end - pos < run {
                    return invalid("block type run too long");
                }
                b.data[pos..pos + run].fill(last);
                pos += run;
            }
        }
        b.decoded = Some(end);
        Ok(())
    }

    fn read_patterns(&mut self, bits: &mut Bits) -> Result<()> {
        let b = self.bundle(Source::Pattern);
        let Some((at, count)) = b.next_chunk(bits) else {
            return Ok(());
        };
        b.check(at, count, "patterns")?;
        for i in 0..count {
            if bits.left() < 2 {
                return invalid("cut short");
            }
            let low = bits.huffman(&b.tree) as i32;
            let high = bits.huffman(&b.tree) as i32;
            b.data[at + i] = low | (high << 4);
        }
        b.decoded = Some(at + count);
        Ok(())
    }

    fn read_colors(&mut self, bits: &mut Bits) -> Result<()> {
        let old_colors = self.revision < b'i';
        let Some((at, count)) = self.bundle(Source::Colors).next_chunk(bits) else {
            return Ok(());
        };
        self.bundle(Source::Colors).check(at, count, "colours")?;
        if bits.left() < 1 {
            return invalid("cut short");
        }
        let color = |this: &mut Self, bits: &mut Bits| {
            this.color_last = bits.huffman(&this.color_high[this.color_last as usize]);
            let low = bits.huffman(&this.bundles[Source::Colors as usize].tree);
            let mut v = ((this.color_last << 4) | low) as i32;
            if old_colors {
                let sign = ((v as u8 as i8) >> 7) as i32;
                v = (((v & 0x7F) ^ sign) - sign) + 0x80;
            }
            v as u8 as i32
        };
        if bits.bit() {
            let v = color(self, bits);
            self.bundle(Source::Colors).data[at..at + count].fill(v);
        } else {
            for i in 0..count {
                if bits.left() < 2 {
                    return invalid("cut short");
                }
                let v = color(self, bits);
                self.bundle(Source::Colors).data[at + i] = v;
            }
        }
        self.bundle(Source::Colors).decoded = Some(at + count);
        Ok(())
    }

    fn read_dcs(&mut self, bits: &mut Bits, source: Source, signed: bool) -> Result<()> {
        const START_BITS: u32 = 11;
        let b = self.bundle(source);
        let Some((at, count)) = b.next_chunk(bits) else {
            return Ok(());
        };
        let start_bits = START_BITS - signed as u32;
        if bits.left() < start_bits as isize {
            return invalid("cut short");
        }
        let mut v = bits.read(start_bits) as i32;
        if signed {
            v = bits.signed_after(v);
        }
        b.check(at, 1, "DC values")?;
        b.data[at] = v as i16 as i32;
        let mut pos = at + 1;
        let rest = count - 1;
        for i in (0..rest).step_by(8) {
            let len = (rest - i).min(8);
            b.check(pos, len, "DC values")?;
            let size = bits.read(4);
            for _ in 0..len {
                if size != 0 {
                    let delta = bits.read(size) as i32;
                    v += bits.signed_after(delta);
                }
                b.data[pos] = v as i16 as i32;
                pos += 1;
                if size != 0 && !(-32768..=32767).contains(&v) {
                    return invalid(format!("DC value {v}"));
                }
            }
        }
        b.decoded = Some(pos);
        Ok(())
    }

    fn decode_plane(
        &mut self,
        frame: &mut Frame,
        bits: &mut Bits,
        index: usize,
        chroma: bool,
    ) -> Result<()> {
        let shift = chroma as u32;
        let bw = (self.width as usize).div_ceil(8 << shift);
        let bh = (self.height as usize).div_ceil(8 << shift);
        let width = (self.width >> shift) as usize;
        let height = (self.height >> shift) as usize;

        if self.revision == b'k' && bits.bit() {
            let fill = bits.read(8) as u8;
            let plane = frame.plane_mut(index);
            for row in 0..height {
                plane.data[row * plane.stride..][..width].fill(fill);
            }
            bits.align32();
            return Ok(());
        }

        self.init_lengths(width.max(8), bw);
        for source in SOURCES {
            self.read_bundle(bits, source)?;
        }

        // Until there's a previous frame, blocks refer to this one.
        let last = self.last.take();
        let result = self.decode_blocks(
            frame,
            last.as_ref().map(|f| f.plane(index)),
            bits,
            index,
            bw,
            bh,
        );
        self.last = last;
        result?;
        bits.align32();
        Ok(())
    }

    fn decode_blocks(
        &mut self,
        frame: &mut Frame,
        prev: Option<&Plane>,
        bits: &mut Bits,
        index: usize,
        bw: usize,
        bh: usize,
    ) -> Result<()> {
        let dst = frame.plane_mut(index);
        let stride = dst.stride;
        let ref_end = ((bw - 1) + stride * (bh - 1)) * 8;
        let coord = |i: u8| (i & 7) as usize + (i >> 3) as usize * stride;
        let mut ublock = [0u8; 64];
        let mut dct = [0i32; 64];
        let mut residue = [0i16; 64];

        for by in 0..bh {
            self.read_block_types(bits, Source::BlockTypes)?;
            self.read_block_types(bits, Source::SubBlockTypes)?;
            self.read_colors(bits)?;
            self.read_patterns(bits)?;
            self.read_motion_values(bits, Source::XOff)?;
            self.read_motion_values(bits, Source::YOff)?;
            self.read_dcs(bits, Source::IntraDc, false)?;
            self.read_dcs(bits, Source::InterDc, true)?;
            self.read_runs(bits)?;

            let mut bx = 0;
            while bx < bw {
                let at = 8 * by * stride + bx * 8;
                let mut block = self.value(Source::BlockTypes) as u8;
                // The other three quarters of a 16x16 block already drawn.
                if (by & 1 == 1 || bx & 1 == 1) && block == SCALED {
                    bx += 2;
                    continue;
                }
                match block {
                    SKIP => copy_block(dst, prev, at, at as isize),
                    SCALED => {
                        block = self.value(Source::SubBlockTypes) as u8;
                        match block {
                            RUN => {
                                if bits.left() < 4 {
                                    return invalid("cut short");
                                }
                                self.read_run_block(bits, |i, v| ublock[i as usize] = v)?;
                            }
                            INTRA => {
                                dct.fill(0);
                                dct[0] = self.value(Source::IntraDc);
                                let q = read_dct_coeffs(bits, &mut dct)?;
                                unquantize(&mut dct, &INTRA_QUANT[q]);
                                idct_put(&mut ublock, 0, 8, &mut dct);
                            }
                            FILL => {
                                let v = self.value(Source::Colors) as u8;
                                for row in 0..16 {
                                    dst.data[at + row * stride..][..16].fill(v);
                                }
                            }
                            PATTERN => {
                                let colors = [
                                    self.value(Source::Colors) as u8,
                                    self.value(Source::Colors) as u8,
                                ];
                                for j in 0..8 {
                                    let mut v = self.value(Source::Pattern);
                                    for i in 0..8 {
                                        ublock[i + j * 8] = colors[(v & 1) as usize];
                                        v >>= 1;
                                    }
                                }
                            }
                            RAW => {
                                for v in &mut ublock {
                                    *v = self.value(Source::Colors) as u8;
                                }
                            }
                            _ => return invalid(format!("16x16 block type {block}")),
                        }
                        if block != FILL {
                            scale_block(&ublock, &mut dst.data, at, stride);
                        }
                        bx += 1;
                    }
                    MOTION => self.motion_copy(dst, prev, at, ref_end)?,
                    RUN => {
                        self.read_run_block(bits, |i, v| dst.data[at + coord(i)] = v)?;
                    }
                    RESIDUE => {
                        self.motion_copy(dst, prev, at, ref_end)?;
                        residue.fill(0);
                        let masks = bits.read(7) as i32;
                        read_residue(bits, &mut residue, masks);
                        for row in 0..8 {
                            for col in 0..8 {
                                let p = &mut dst.data[at + row * stride + col];
                                *p = p.wrapping_add(residue[row * 8 + col] as u8);
                            }
                        }
                    }
                    INTRA => {
                        dct.fill(0);
                        dct[0] = self.value(Source::IntraDc);
                        let q = read_dct_coeffs(bits, &mut dct)?;
                        unquantize(&mut dct, &INTRA_QUANT[q]);
                        idct_put(&mut dst.data, at, stride, &mut dct);
                    }
                    FILL => {
                        let v = self.value(Source::Colors) as u8;
                        for row in 0..8 {
                            dst.data[at + row * stride..][..8].fill(v);
                        }
                    }
                    INTER => {
                        self.motion_copy(dst, prev, at, ref_end)?;
                        dct.fill(0);
                        dct[0] = self.value(Source::InterDc);
                        let q = read_dct_coeffs(bits, &mut dct)?;
                        unquantize(&mut dct, &INTER_QUANT[q]);
                        idct_add(&mut dst.data, at, stride, &mut dct);
                    }
                    PATTERN => {
                        let colors = [
                            self.value(Source::Colors) as u8,
                            self.value(Source::Colors) as u8,
                        ];
                        for i in 0..8 {
                            let mut v = self.value(Source::Pattern);
                            for j in 0..8 {
                                dst.data[at + i * stride + j] = colors[(v & 1) as usize];
                                v >>= 1;
                            }
                        }
                    }
                    RAW => {
                        for i in 0..8 {
                            for j in 0..8 {
                                dst.data[at + i * stride + j] = self.value(Source::Colors) as u8;
                            }
                        }
                    }
                    _ => return invalid(format!("block type {block}")),
                }
                bx += 1;
            }
        }
        Ok(())
    }

    /// Fills a block from runs of colours along one of the scan patterns.
    fn read_run_block(&mut self, bits: &mut Bits, mut put: impl FnMut(u8, u8)) -> Result<()> {
        let mut scan = PATTERNS[bits.read(4) as usize].iter().copied();
        let mut filled = 0;
        loop {
            let run = self.value(Source::Run) as usize + 1;
            filled += run;
            if filled > 64 {
                return invalid("run past the block's end");
            }
            if bits.bit() {
                let v = self.value(Source::Colors) as u8;
                for _ in 0..run {
                    put(scan.next().unwrap(), v);
                }
            } else {
                for _ in 0..run {
                    let v = self.value(Source::Colors) as u8;
                    put(scan.next().unwrap(), v);
                }
            }
            if filled >= 63 {
                break;
            }
        }
        if filled == 63 {
            let v = self.value(Source::Colors) as u8;
            put(scan.next().unwrap(), v);
        }
        Ok(())
    }

    fn motion_copy(
        &mut self,
        dst: &mut Plane,
        prev: Option<&Plane>,
        at: usize,
        ref_end: usize,
    ) -> Result<()> {
        let x = self.value(Source::XOff) as i8 as isize;
        let y = self.value(Source::YOff) as i8 as isize;
        let from = at as isize + x + y * dst.stride as isize;
        if from < 0 || from as usize > ref_end {
            return invalid(format!("motion vector {x},{y} points outside the frame"));
        }
        copy_block(dst, prev, at, from);
        Ok(())
    }
}

/// Copies an 8x8 block into `dst` at `at` from `from` in `prev`, or from
/// `dst` itself a row at a time when there's no previous frame.
fn copy_block(dst: &mut Plane, prev: Option<&Plane>, at: usize, from: isize) {
    let stride = dst.stride;
    let from = from as usize;
    for row in 0..8 {
        let (d, s) = (at + row * stride, from + row * stride);
        match prev {
            Some(prev) => dst.data[d..d + 8].copy_from_slice(&prev.data[s..s + 8]),
            None => dst.data.copy_within(s..s + 8, d),
        }
    }
}

/// Reads a block's DCT coefficients into `block` and returns its quantizer.
fn read_dct_coeffs(bits: &mut Bits, block: &mut [i32; 64]) -> Result<usize> {
    if bits.left() < 4 {
        return invalid("cut short");
    }
    let mut lists = CoefficientLists::new(&[(4, 0), (24, 0), (44, 0), (1, 3), (2, 3), (3, 3)]);
    let mut level = bits.read(4) as i32 - 1;
    while level >= 0 {
        lists.pass(bits, &mut |bits, index| {
            let value = if level == 0 {
                if bits.bit() { -1 } else { 1 }
            } else {
                let v = (bits.read(level as u32) | (1 << level)) as i32;
                if bits.bit() { -v } else { v }
            };
            block[SCAN[index] as usize] = value;
            true
        });
        level -= 1;
    }
    Ok(bits.read(4) as usize)
}

/// Adds the residue left after motion compensation, coded a bit plane at a
/// time until `masks` values have been read.
fn read_residue(bits: &mut Bits, block: &mut [i16; 64], mut masks: i32) {
    let mut lists = CoefficientLists::new(&[(4, 0), (24, 0), (44, 0), (0, 2)]);
    let mut nonzero = Vec::with_capacity(64);
    let mut mask = 1i16 << bits.read(3);
    while mask != 0 {
        for &at in &nonzero {
            if !bits.bit() {
                continue;
            }
            let v: &mut i16 = &mut block[at];
            *v = if *v < 0 {
                v.wrapping_sub(mask)
            } else {
                v.wrapping_add(mask)
            };
            masks -= 1;
            if masks < 0 {
                return;
            }
        }
        let more = lists.pass(bits, &mut |bits, index| {
            let at = SCAN[index] as usize;
            nonzero.push(at);
            block[at] = if bits.bit() { -mask } else { mask };
            masks -= 1;
            masks >= 0
        });
        if !more {
            return;
        }
        mask >>= 1;
    }
}

/// Which coefficients are still to be coded, as DCT and residue blocks
/// track them: entries flagged by a bit either split into four further
/// entries or have their coefficients coded there and then.
struct CoefficientLists {
    coef: [usize; 128],
    mode: [u8; 128],
    start: usize,
    end: usize,
}

impl CoefficientLists {
    fn new(initial: &[(usize, u8)]) -> Self {
        let mut lists = CoefficientLists {
            coef: [0; 128],
            mode: [0; 128],
            start: 64,
            end: 64,
        };
        for &(coef, mode) in initial {
            lists.coef[lists.end] = coef;
            lists.mode[lists.end] = mode;
            lists.end += 1;
        }
        lists
    }

    /// One pass down the lists; `put` codes a coefficient and returns false
    /// to stop.
    fn pass(&mut self, bits: &mut Bits, put: &mut impl FnMut(&mut Bits, usize) -> bool) -> bool {
        let mut pos = self.start;
        while pos < self.end {
            if (self.mode[pos] == 0 && self.coef[pos] == 0) || !bits.bit() {
                pos += 1;
                continue;
            }
            let mut c = self.coef[pos];
            match self.mode[pos] {
                0 | 2 => {
                    if self.mode[pos] == 0 {
                        self.coef[pos] = c + 4;
                        self.mode[pos] = 1;
                    } else {
                        self.coef[pos] = 0;
                        self.mode[pos] = 0;
                        pos += 1;
                    }
                    for _ in 0..4 {
                        if bits.bit() {
                            self.start -= 1;
                            self.coef[self.start] = c;
                            self.mode[self.start] = 3;
                        } else if !put(bits, c) {
                            return false;
                        }
                        c += 1;
                    }
                }
                1 => {
                    self.mode[pos] = 2;
                    for _ in 0..3 {
                        c += 4;
                        self.coef[self.end] = c;
                        self.mode[self.end] = 2;
                        self.end += 1;
                    }
                }
                _ => {
                    let more = put(bits, c);
                    self.coef[pos] = 0;
                    self.mode[pos] = 0;
                    pos += 1;
                    if !more {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// Scales coefficients by the quantizer's matrix. Ones never set are zero
/// and stay so.
fn unquantize(block: &mut [i32; 64], quant: &[i32; 64]) {
    for (i, &q) in quant.iter().enumerate() {
        let at = SCAN[i] as usize;
        block[at] = block[at].wrapping_mul(q) >> 11;
    }
}

const A1: i32 = 2896;
const A2: i32 = 2217;
const A3: i32 = 3784;
const A4: i32 = -5352;

fn mul(x: i32, y: i32) -> i32 {
    x.wrapping_mul(y) >> 11
}

/// One 8-point pass of the inverse DCT.
fn idct_1d(src: [i32; 8]) -> [i32; 8] {
    let [s0, s1, s2, s3, s4, s5, s6, s7] = src;
    let a0 = s0.wrapping_add(s4);
    let a1 = s0.wrapping_sub(s4);
    let a2 = s2.wrapping_add(s6);
    let a3 = mul(A1, s2.wrapping_sub(s6));
    let a4 = s5.wrapping_add(s3);
    let a5 = s5.wrapping_sub(s3);
    let a6 = s1.wrapping_add(s7);
    let a7 = s1.wrapping_sub(s7);
    let b0 = a4.wrapping_add(a6);
    let b1 = mul(A3, a5.wrapping_add(a7));
    let b2 = mul(A4, a5).wrapping_sub(b0).wrapping_add(b1);
    let b3 = mul(A1, a6.wrapping_sub(a4)).wrapping_sub(b2);
    let b4 = mul(A2, a7).wrapping_add(b3).wrapping_sub(b1);
    [
        a0.wrapping_add(a2).wrapping_add(b0),
        a1.wrapping_add(a3).wrapping_sub(a2).wrapping_add(b2),
        a1.wrapping_sub(a3).wrapping_add(a2).wrapping_add(b3),
        a0.wrapping_sub(a2).wrapping_sub(b4),
        a0.wrapping_sub(a2).wrapping_add(b4),
        a1.wrapping_sub(a3).wrapping_add(a2).wrapping_sub(b3),
        a1.wrapping_add(a3).wrapping_sub(a2).wrapping_sub(b2),
        a0.wrapping_add(a2).wrapping_sub(b0),
    ]
}

/// The inverse DCT, columns then rows, with each row's results rounded.
fn idct(block: &[i32; 64]) -> [i32; 64] {
    let mut temp = [0i32; 64];
    for col in 0..8 {
        let src: [i32; 8] = std::array::from_fn(|r| block[col + r * 8]);
        let out = if src[1..].iter().all(|&v| v == 0) {
            [src[0]; 8]
        } else {
            idct_1d(src)
        };
        for r in 0..8 {
            temp[col + r * 8] = out[r];
        }
    }
    let mut result = [0i32; 64];
    for row in 0..8 {
        let out = idct_1d(temp[row * 8..row * 8 + 8].try_into().unwrap());
        for c in 0..8 {
            result[row * 8 + c] = out[c].wrapping_add(0x7F) >> 8;
        }
    }
    result
}

fn idct_put(dst: &mut [u8], at: usize, stride: usize, block: &mut [i32; 64]) {
    let out = idct(block);
    for row in 0..8 {
        for col in 0..8 {
            dst[at + row * stride + col] = out[row * 8 + col] as u8;
        }
    }
}

fn idct_add(dst: &mut [u8], at: usize, stride: usize, block: &mut [i32; 64]) {
    let out = idct(block);
    for row in 0..8 {
        for col in 0..8 {
            let p = &mut dst[at + row * stride + col];
            *p = p.wrapping_add(out[row * 8 + col] as u8);
        }
    }
}

/// Draws an 8x8 block at twice the size.
fn scale_block(src: &[u8; 64], dst: &mut [u8], at: usize, stride: usize) {
    for j in 0..8 {
        for i in 0..8 {
            let v = src[j * 8 + i];
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                dst[at + (j * 2 + dy) * stride + i * 2 + dx] = v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_only_block_is_flat() {
        let mut block = [0i32; 64];
        block[0] = 100 << 8;
        assert!(idct(&block).iter().all(|&v| v == 100));
    }

    #[test]
    fn planes_cover_whole_16x16_blocks() {
        let frame = Frame::new(450, 253, false, false);
        assert_eq!(
            (frame.y.stride, frame.y.data.len() / frame.y.stride),
            (464, 256)
        );
        assert_eq!((frame.u.width, frame.u.height), (225, 127));
        assert_eq!(
            (frame.u.stride, frame.u.data.len() / frame.u.stride),
            (240, 128)
        );
    }
}
