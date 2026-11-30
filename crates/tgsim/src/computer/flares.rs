//! The flares a computer player heeds: its allies' team commands, and
//! those its own side gave all its allies.

use super::picture::Picture;
use crate::Piece;

/// What a flare asks for, by the order its template gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asks {
    Attack,
    Defend,
    Explore,
}

/// A flare as a computer player heeds it.
#[derive(Debug, Clone)]
pub(super) struct Heeded {
    pub asks: Asks,
    /// The thing it's on, if any.
    pub on: Option<Piece>,
    /// Where it is: on the thing it's on while its side sees the flare,
    /// else where it was placed.
    pub at: [f32; 2],
    pub region: Option<usize>,
    pub priority: f32,
    /// Whether it makes a goal on its thing: only one placed for this side
    /// by another, since the computer player began.
    pub own_goal: bool,
}

/// The flares side `picture.player` heeds, by a computer player that
/// began at tick `since`, each at `priority`.
pub(super) fn heeded(picture: &Picture, since: u64, priority: f32) -> Vec<Heeded> {
    let world = picture.world;
    let player = picture.player;
    let mut out = Vec::new();
    for flare in &world.flares {
        let asks = match world.rules.flares.get(&flare.template) {
            Some(t) if t.command.as_str() == "kill" => Asks::Attack,
            Some(t) if t.command.as_str() == "guard" => Asks::Defend,
            Some(t) if t.command.as_str() == "explore" => Asks::Explore,
            _ => continue,
        };
        let for_it = world.flare_for(flare).contains(&player);
        let own = flare.owner == player && flare.to.is_none();
        if !for_it && !own {
            continue;
        }
        let at = match world.sees_flare(player, flare) {
            true => world.flare_position(flare),
            false => flare.at,
        };
        out.push(Heeded {
            asks,
            on: world.flare_anchor(flare),
            at,
            region: picture.region(at),
            priority,
            own_goal: for_it && world.flare_placed(flare) >= since,
        });
    }
    out
}

/// The strongest of `flares`, or 0 with none: of several on one goal,
/// only the strongest counts.
pub(super) fn strongest<'a>(flares: impl IntoIterator<Item = &'a Heeded>) -> f32 {
    (flares.into_iter()).map(|f| f.priority).fold(0.0, f32::max)
}
