//! Spreading markers apart, for start locations and balanced groups: each
//! is nudged away from those too near it, and the best layout seen wins.

use super::land::len;
use super::numbers::Numbers;

/// Distances closer than this count as none.
pub const HAIR: f32 = 0.0001;

/// How a set of markers is spread.
pub struct Spread {
    /// Where each starts.
    pub at: Vec<[f32; 2]>,
    /// The first step, and how much a step grows or shrinks by.
    pub step: [f32; 2],
    /// How far in from the map's edges a marker stays.
    pub margin: f32,
    pub size: [f32; 2],
    /// The most iterations, and how many net worse ones end it early.
    pub iterations: u32,
    pub worse: u32,
}

/// What pushes a marker, besides the other markers.
pub trait Pushes {
    /// How far apart markers `a` and `b` want to be.
    fn wanted(&self, a: usize, b: usize) -> f32;

    /// Points marker `a` keeps away from at `at`, each with how far it
    /// wants to be.
    fn fixed(&self, _a: usize) -> Vec<([f32; 2], f32)> {
        Vec::new()
    }

    /// Whether marker `a` may move to `to`.
    fn allows(&mut self, _a: usize, _to: [f32; 2]) -> bool {
        true
    }
}

/// The best layout `spread` reaches.
pub fn spread(spread: Spread, pushes: &mut impl Pushes, numbers: &mut Numbers) -> Vec<[f32; 2]> {
    let Spread {
        mut at,
        step: [first, delta],
        margin,
        size,
        iterations,
        worse: most_worse,
    } = spread;
    let mut steps = vec![first; at.len()];
    let mut best = at.clone();
    let mut lowest = f32::INFINITY;
    let mut previous = f32::INFINITY;
    let mut worse = 0;
    for iteration in 0..=iterations {
        let mut score = 0.0;
        let mut pushed = vec![[0.0_f32; 2]; at.len()];
        for a in 0..at.len() {
            let others = (0..at.len())
                .filter(|&b| b != a)
                .map(|b| (at[b], pushes.wanted(a, b)));
            let near: Vec<_> = others.chain(pushes.fixed(a)).collect();
            for (b, wanted) in near {
                score += push(at[a], b, wanted, &mut pushed[a], numbers);
            }
        }
        if score < lowest {
            lowest = score;
            best.clone_from(&at);
            worse = u32::saturating_sub(worse, 1);
        }
        if score < HAIR {
            break;
        }
        let better = score < previous;
        if !better {
            worse += 1;
            if worse > most_worse {
                break;
            }
        }
        previous = score;
        if iteration == iterations {
            break;
        }
        for a in 0..at.len() {
            let [px, py] = pushed[a];
            let length = len(px, py);
            let [ux, uy] = match length > 0.0 {
                true => [px / length, py / length],
                false => [px, py],
            };
            let to = [
                (at[a][0] + ux * steps[a]).clamp(margin, size[0] - margin - HAIR),
                (at[a][1] + uy * steps[a]).clamp(margin, size[1] - margin - HAIR),
            ];
            if pushes.allows(a, to) {
                at[a] = to;
            } else {
                steps[a] += delta;
            }
        }
        for step in &mut steps {
            match better {
                true => *step += delta,
                false if *step > delta => *step -= delta,
                false => {}
            }
        }
    }
    best
}

/// Adds to `pushed` the push on a marker at `a` from a point at `b` it
/// wants to be `wanted` from, giving the shortfall.
fn push(
    a: [f32; 2],
    b: [f32; 2],
    wanted: f32,
    pushed: &mut [f32; 2],
    numbers: &mut Numbers,
) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let mut length = len(dx, dy);
    let towards = match length < HAIR {
        true => {
            length = 0.5;
            numbers.direction()
        }
        false => [dx / length, dy / length],
    };
    if length > wanted || wanted <= 0.0 {
        return 0.0;
    }
    let by = (length - wanted) / wanted;
    pushed[0] += towards[0] * by;
    pushed[1] += towards[1] * by;
    wanted - length
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Apart(f32);

    impl Pushes for Apart {
        fn wanted(&self, _: usize, _: usize) -> f32 {
            self.0
        }
    }

    #[test]
    fn markers_on_one_spot_spread_apart() {
        let spread_out = spread(
            Spread {
                at: vec![[100.0, 100.0]; 4],
                step: [2.0, 2.0],
                margin: 2.2,
                size: [200.0, 200.0],
                iterations: 120,
                worse: 8,
            },
            &mut Apart(67.0),
            &mut Numbers::seeded(3),
        );
        for (i, a) in spread_out.iter().enumerate() {
            for b in &spread_out[i + 1..] {
                assert!(len(a[0] - b[0], a[1] - b[1]) > 30.0, "{spread_out:?}");
            }
        }
    }

    #[test]
    fn markers_far_enough_apart_stay() {
        let at = vec![[10.0, 10.0], [190.0, 190.0]];
        let spread_out = spread(
            Spread {
                at: at.clone(),
                step: [2.0, 2.0],
                margin: 2.2,
                size: [200.0, 200.0],
                iterations: 120,
                worse: 8,
            },
            &mut Apart(50.0),
            &mut Numbers::seeded(3),
        );
        assert_eq!(spread_out, at);
    }
}
