//! Helpers for searches that go nearest first.

use std::cmp::Ordering;

/// How far apart two points are.
pub(crate) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    libm::hypotf(a[0] - b[0], a[1] - b[1])
}

/// Something by how far it is, which a [`BinaryHeap`](std::collections::BinaryHeap)
/// gives back nearest first.
pub(crate) struct Nearest<T>(pub f32, pub T);

impl<T> PartialEq for Nearest<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl<T> Eq for Nearest<T> {}

impl<T> PartialOrd for Nearest<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Nearest<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0)
    }
}
