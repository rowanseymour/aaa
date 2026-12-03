//! The match's random numbers, which every random choice in generating a
//! map is drawn from, so the same seed makes the same map everywhere.

/// What a seed is mixed with, and the state a seed that mixes to 0 gets.
const MIX: u32 = 0x8E4B_12A5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numbers {
    state: u32,
}

impl Numbers {
    pub fn seeded(seed: u32) -> Numbers {
        let state = ((seed << 16) | seed) ^ MIX;
        Numbers {
            state: if state == 0 { MIX } else { state },
        }
    }

    /// The state reached so far, which seeds the next try when one fails.
    pub fn state(&self) -> u32 {
        self.state
    }

    pub fn draw(&mut self) -> u32 {
        let p = u64::from(self.state)
            .wrapping_mul(1_103_515_245)
            .wrapping_add(12_345);
        self.state = p as u32;
        (p >> 16) as u32
    }

    /// One of `n` things, counting from 0; 0 when there are none.
    pub fn pick(&mut self, n: usize) -> usize {
        let draw = self.draw() as usize;
        draw.checked_rem(n).unwrap_or(0)
    }

    /// A fraction from 0 up to but not including 1.
    pub fn fraction(&mut self) -> f32 {
        let u = (f64::from(self.draw()) / 4_294_967_296.0) as f32;
        // Single precision rounds the very top draws up to 1.
        u.min(1.0 - f32::EPSILON / 2.0)
    }

    /// A value from `range`'s first end towards its second.
    pub fn within(&mut self, [low, high]: [f32; 2]) -> f32 {
        low + self.fraction() * (high - low)
    }

    /// One of 2048 evenly spaced directions, unit length.
    pub fn direction(&mut self) -> [f32; 2] {
        let k = self.draw() % 2048;
        let angle = k as f32 * std::f32::consts::TAU / 2048.0;
        [libm::cosf(angle), libm::sinf(angle)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeding_mixes_the_seed() {
        assert_eq!(Numbers::seeded(0).state(), 2_387_284_645);
        assert_eq!(Numbers::seeded(1).state(), 2_387_219_108);
    }

    #[test]
    fn draws_step_the_state() {
        let mut numbers = Numbers::seeded(1);
        assert_eq!(numbers.draw(), 127_743_504);
        assert_eq!(numbers.state(), 907_024_397);
    }

    #[test]
    fn fractions_stay_below_one() {
        let mut numbers = Numbers::seeded(7);
        assert!(
            (0..10_000)
                .map(|_| numbers.fraction())
                .all(|u| (0.0..1.0).contains(&u))
        );
    }
}
