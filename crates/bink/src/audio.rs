// Ported from FFmpeg's libavcodec/binkaudio.c, Copyright (c) 2007-2011 Peter
// Ross and (c) 2009 Daniel Verkamp, under the LGPL 2.1 or later (see the
// crate's README).

use std::sync::Arc;

use rustdct::{DctPlanner, TransformType2And3};

use crate::bits::Bits;
use crate::tables::CRITICAL_FREQUENCIES;
use crate::{AudioTrack, Error, Result, invalid};

/// Coefficients after the first two are coded in runs of these many times 8.
const RUN_LENGTHS: [usize; 16] = [2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 32, 64];

/// Decodes a track's packets into 32-bit float samples.
pub struct AudioDecoder {
    channels: usize,
    sample_rate: u32,
    /// Samples per channel in a block's transform.
    frame_len: usize,
    /// Samples per channel each block crossfades into the next.
    overlap_len: usize,
    root: f32,
    quant_table: [f32; 96],
    num_bands: usize,
    bands: [usize; 26],
    previous: [Vec<f32>; 2],
    first: bool,
    dct: Arc<dyn TransformType2And3<f32>>,
    coeffs: Vec<f32>,
    scratch: Vec<f32>,
    output: [Vec<f32>; 2],
}

impl AudioDecoder {
    pub fn new(track: &AudioTrack) -> Result<Self> {
        if !track.dct {
            return Err(Error::Unsupported("audio coded with an RDFT".into()));
        }
        if !(1..=2).contains(&track.channels) {
            return Err(Error::Unsupported(format!(
                "{} audio channels",
                track.channels
            )));
        }
        let sample_rate = track.sample_rate;
        if sample_rate == 0 {
            return invalid("audio at 0 Hz");
        }
        let frame_len_bits = match sample_rate {
            0..22050 => 9,
            22050..44100 => 10,
            _ => 11,
        };
        let frame_len = 1usize << frame_len_bits;
        let overlap_len = frame_len / 16;
        let root = (frame_len as f64 / ((frame_len as f64).sqrt() * 32768.0)) as f32;
        let quant_table = std::array::from_fn(|i| (i as f32 * 0.152_891_65_f32).exp() * root);

        let half_rate = (sample_rate as usize).div_ceil(2);
        let mut num_bands = 1;
        while num_bands < 25 && half_rate > CRITICAL_FREQUENCIES[num_bands - 1] as usize {
            num_bands += 1;
        }
        let mut bands = [0; 26];
        bands[0] = 2;
        for i in 1..num_bands {
            bands[i] = (CRITICAL_FREQUENCIES[i - 1] as usize * frame_len / half_rate) & !1;
        }
        bands[num_bands] = frame_len;

        let dct = DctPlanner::new().plan_dct3(frame_len);
        let scratch = vec![0.0; dct.get_scratch_len()];
        Ok(AudioDecoder {
            channels: track.channels as usize,
            sample_rate,
            frame_len,
            overlap_len,
            root,
            quant_table,
            num_bands,
            bands,
            previous: [vec![0.0; overlap_len], vec![0.0; overlap_len]],
            first: true,
            dct,
            coeffs: vec![0.0; frame_len],
            scratch,
            output: [vec![0.0; frame_len], vec![0.0; frame_len]],
        })
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Decodes one packet, appending its samples to `out`, channels
    /// interleaved.
    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<()> {
        if packet.len() < 4 {
            return invalid("audio packet too small");
        }
        let mut bits = Bits::new(packet);
        // The size it decodes to, which the blocks say for themselves.
        bits.skip(32);
        while bits.left() > 0 {
            self.decode_block(&mut bits)?;
            bits.align32();
            let samples = self.frame_len - self.overlap_len;
            for i in 0..samples {
                for channel in &self.output[..self.channels] {
                    out.push(channel[i]);
                }
            }
        }
        Ok(())
    }

    fn decode_block(&mut self, bits: &mut Bits) -> Result<()> {
        bits.skip(2);
        for ch in 0..self.channels {
            if bits.left() < 58 {
                return invalid("audio block cut short");
            }
            let coeffs = &mut self.coeffs;
            coeffs[0] = read_float(bits) * self.root;
            coeffs[1] = read_float(bits) * self.root;

            if bits.left() < self.num_bands as isize * 8 {
                return invalid("audio block cut short");
            }
            let mut quant = [0.0f32; 25];
            for q in &mut quant[..self.num_bands] {
                *q = self.quant_table[(bits.read(8) as usize).min(95)];
            }

            let mut band = 0;
            let mut q = quant[0];
            let mut i = 2;
            while i < self.frame_len {
                let run = if bits.bit() {
                    RUN_LENGTHS[bits.read(4) as usize] * 8
                } else {
                    8
                };
                let end = (i + run).min(self.frame_len);
                let width = bits.read(4);
                if width == 0 {
                    coeffs[i..end].fill(0.0);
                    i = end;
                    while self.bands[band] < i {
                        q = quant[band];
                        band += 1;
                    }
                } else {
                    while i < end {
                        if self.bands[band] == i {
                            q = quant[band];
                            band += 1;
                        }
                        let coeff = bits.read(width);
                        coeffs[i] = match coeff {
                            0 => 0.0,
                            _ if bits.bit() => -q * coeff as f32,
                            _ => q * coeff as f32,
                        };
                        i += 1;
                    }
                }
            }

            // An inverse DCT. The coded first coefficient is half what this
            // DCT-III takes.
            let output = &mut self.output[ch];
            output.copy_from_slice(coeffs);
            output[0] *= 2.0;
            self.dct
                .process_dct3_with_scratch(output, &mut self.scratch);
            let scale = 2.0 / self.frame_len as f32;
            for v in output.iter_mut() {
                *v *= scale;
            }
        }

        let count = self.overlap_len * self.channels;
        for ch in 0..self.channels {
            let output = &mut self.output[ch];
            if !self.first {
                for i in 0..self.overlap_len {
                    let j = ch + i * self.channels;
                    output[i] = (self.previous[ch][i] * (count - j) as f32 + output[i] * j as f32)
                        / count as f32;
                }
            }
            self.previous[ch].copy_from_slice(&output[self.frame_len - self.overlap_len..]);
        }
        self.first = false;
        Ok(())
    }
}

/// A float coded as a 5-bit exponent, 23-bit mantissa and sign.
fn read_float(bits: &mut Bits) -> f32 {
    let power = bits.read(5) as i32;
    let f = bits.read(23) as f32 * 2f32.powi(power - 23);
    if bits.bit() { -f } else { f }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transform the decoder relies on: x[k] = X[0]/2 + sum of X[n]
    /// cos(pi n (2k + 1) / 2N).
    #[test]
    fn dct3_halves_the_first_coefficient() {
        let input: Vec<f32> = (0..16).map(|i| (i as f32 * 0.37).sin()).collect();
        let mut output = input.clone();
        DctPlanner::new().plan_dct3(16).process_dct3(&mut output);
        for (k, &got) in output.iter().enumerate() {
            let want = input[0] / 2.0
                + (1..16)
                    .map(|n| {
                        let angle = std::f32::consts::PI * n as f32 * (2 * k + 1) as f32 / 32.0;
                        input[n] * angle.cos()
                    })
                    .sum::<f32>();
            assert!((got - want).abs() < 1e-4, "{k}: {got} vs {want}");
        }
    }
}
