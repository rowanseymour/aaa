//! The tiles a growing blob has reached but not painted, cheapest first,
//! with ties falling as the spec's binary heap orders them.

/// The most tiles that can wait.
pub const MOST_WAITING: usize = 8092;

#[derive(Debug, Default)]
pub struct Waiting {
    slots: Vec<(f32, usize)>,
}

impl Waiting {
    /// Adds a tile at a cost; false, adding nothing, when full.
    pub fn push(&mut self, cost: f32, tile: usize) -> bool {
        if self.slots.len() >= MOST_WAITING {
            return false;
        }
        self.slots.push((cost, tile));
        let mut i = self.slots.len() - 1;
        while i > 0 {
            let parent = (i - 1) / 2;
            if self.slots[i].0 >= self.slots[parent].0 {
                break;
            }
            self.slots.swap(i, parent);
            i = parent;
        }
        true
    }

    pub fn pop(&mut self) -> Option<usize> {
        let last = self.slots.pop()?;
        let Some(first) = self.slots.first_mut() else {
            return Some(last.1);
        };
        let taken = std::mem::replace(first, last).1;
        let mut i = 0;
        loop {
            let (left, right) = (2 * i + 1, 2 * i + 2);
            let child = match (self.slots.get(left), self.slots.get(right)) {
                (Some(l), Some(r)) if r.0 <= l.0 => right,
                (Some(_), _) => left,
                _ => break,
            };
            if self.slots[i].0 <= self.slots[child].0 {
                break;
            }
            self.slots.swap(i, child);
            i = child;
        }
        Some(taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheapest_comes_first() {
        let mut waiting = Waiting::default();
        for (cost, tile) in [(3.0, 0), (1.0, 1), (2.0, 2), (0.5, 3)] {
            waiting.push(cost, tile);
        }
        let order: Vec<_> = std::iter::from_fn(|| waiting.pop()).collect();
        assert_eq!(order, [3, 1, 2, 0]);
    }

    #[test]
    fn ties_go_to_the_right_child() {
        let mut waiting = Waiting::default();
        for tile in 0..4 {
            waiting.push(1.0, tile);
        }
        // 0 is taken; 3 moves to the top, then down to the right child's
        // place, as its children tie and it doesn't cost more than them.
        let order: Vec<_> = std::iter::from_fn(|| waiting.pop()).collect();
        assert_eq!(order, [0, 3, 2, 1]);
    }

    #[test]
    fn it_holds_only_so_many() {
        let mut waiting = Waiting::default();
        assert!((0..MOST_WAITING).all(|t| waiting.push(0.0, t)));
        assert!(!waiting.push(0.0, MOST_WAITING));
    }
}
