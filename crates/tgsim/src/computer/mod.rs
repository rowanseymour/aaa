//! What plays a side in place of a person.

mod air;
mod bombarding;
mod choosing;
mod delivering;
mod economy;
mod fighting;
mod flares;
mod giving;
mod keeping;
mod learning;
mod liking;
mod operations;
mod pacing;
mod picture;
mod planner;
mod route;
#[cfg(test)]
mod tests;

pub use pacing::{Batch, Gap, Pacing, Turns};
pub use planner::Planner;

use crate::World;

/// Gives the orders of one side nobody else plays. Only whatever hosts
/// the match runs one, and what it orders reaches every copy of the
/// match as a person's orders do, so it needn't decide the same way
/// twice. It thinks in the host's turn, holding up everyone, so it has to
/// be quick: work that takes longer is spread over turns, or done apart and
/// taken up once it's done.
pub trait ComputerPlayer: Send + Sync {
    /// The orders it gives side `player` as the match stands in `world`,
    /// before each tick it's played, a batch for each think it has, which
    /// may come only when `turns`, shared by the computer players on its
    /// machine, lets it.
    fn think(&mut self, world: &World, player: u32, turns: &mut Turns) -> Vec<Batch>;
}

/// A computer player that gives no orders, leaving its side's things to
/// do what they do unordered.
#[derive(Debug, Default, Clone, Copy)]
pub struct Idle;

impl ComputerPlayer for Idle {
    fn think(&mut self, _: &World, _: u32, _: &mut Turns) -> Vec<Batch> {
        Vec::new()
    }
}
