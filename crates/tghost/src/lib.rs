//! Setting a match up from the game's data, and playing one with no window:
//! what a server of matches is built from.

mod client;
mod clock;
mod computers;
mod door;
mod film;
mod host;
mod link;
mod lobby;
mod names;
mod pausing;
pub mod presets;
pub mod protocol;
pub mod save;
mod sending;
mod setup;
mod slots;
mod succession;
#[cfg(test)]
mod testing;

pub use client::{Client, NotJoined, enter, join, welcome};
pub use clock::Clock;
pub use computers::Profiles;
pub use door::{Refusal, refuse};
pub use film::{Film, NotFilm};
pub use host::{Charge, Event, Host, allows};
pub use link::{Link, Local, Lost, pair};
use link::{packet_loss, ping, unheard};
pub use lobby::{COUNTDOWN, Choice, Entry, Guest, Lobby, Staging, Told, enter_lobby};
pub use names::{NAME_LONGEST, Naming, default_name, name};
pub(crate) use names::{typeable, unique};
pub use protocol::Hearers;
pub use sending::{Holding, Part, sendable, sum};
pub use setup::{Setup, Started, factions, fresh_seed, nations, side_handicaps, start};
pub use slots::Slots;
pub use succession::{AGAIN, PLACE, Reach, Succession};

/// How many of `voters` it takes to carry a vote: more than half.
pub(crate) fn majority(voters: usize) -> u32 {
    voters as u32 / 2 + 1
}
