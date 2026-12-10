//! Letting people in: links greeted as they connect, what each asks to
//! come in as, and why one isn't let in.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tgdata::Install;

use crate::Link;
use crate::protocol::{Join, LONGEST_HEARD, PROTOCOL, ToClient, decode, encode};

/// The most waiting to say what they want that a door keeps links to.
pub(crate) const GREETED: usize = 32;

/// How long one greeted has to ask to come in, which a machine does as
/// soon as it's connected, before it's let go to make room.
pub(crate) const JOINING: Duration = Duration::from_secs(10);

/// Links to those that have yet to ask to come in, each with when it came.
pub(crate) struct Door<L>(Vec<(L, Instant)>);

impl<L> Default for Door<L> {
    fn default() -> Self {
        Door(Vec::new())
    }
}

impl<L: Link> Door<L> {
    /// Keeps `link`, which came `now`, until it asks to come in, unless
    /// as many are kept as can be, when it's refused.
    pub fn greet(&mut self, mut link: L, now: Instant) {
        match self.0.len() < GREETED {
            true => self.0.push((link, now)),
            false => refuse(&mut link, Refusal::Full),
        }
    }

    /// Those that have asked to come in since this was last asked, at
    /// `now`, with what each asked as; those that can't are refused. Once
    /// it's too `late` for anyone to come in, none is waited on.
    pub fn asked(&mut self, now: Instant, late: bool) -> Vec<Result<(L, Join), Refusal>> {
        let mut asked = Vec::new();
        for (mut link, at) in std::mem::take(&mut self.0) {
            let join = match link.receive() {
                Ok(None) if !late && now < at + JOINING => {
                    self.0.push((link, at));
                    continue;
                }
                // Too late to ask, as it's told on not being let in.
                Ok(None) if late => Err(Refusal::Begun),
                Ok(None) | Err(_) => Err(Refusal::Lost),
                Ok(Some(message)) => joining(&message),
            };
            asked.push(match join {
                Ok(join) => Ok((link, join)),
                Err(refusal) => {
                    refuse(&mut link, refusal);
                    Err(refusal)
                }
            });
        }
        asked
    }
}

/// Why a client wasn't let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// The match has begun, and what it's been given so far isn't passed
    /// on.
    Begun,
    /// The match hasn't this player.
    NoPlayer(u32),
    /// Another client gives this player's orders.
    Taken(u32),
    /// Its link was lost, or it asked with what isn't a message.
    Lost,
    /// It speaks another version of the protocol than the host's, which
    /// is this one.
    Protocol(u32),
    /// The host has as many clients, or as many waiting to ask, as it
    /// will have.
    Full,
    /// It asked without the game's password.
    Password,
    /// It was put out of the game being set up.
    Kicked,
    /// Its install is another release or game than the host's.
    Version,
    /// Its install reads from other data sources than the host's.
    Sources,
    /// Its install has other mods than the host's.
    Mods,
    /// Its install defines what's played otherwise than the host's.
    Data,
    /// The host that made the game is gone, and the one in its place lets
    /// nobody new in.
    NotOriginal,
}

/// Why a machine with the install `theirs` can't join one with `own`, on
/// the checks made before the password's.
pub(crate) fn other_version(own: &Install, theirs: &Install) -> Option<Refusal> {
    (own.version != theirs.version || own.game != theirs.game).then_some(Refusal::Version)
}

/// Why a machine with the install `theirs` can't join one with `own`, on
/// the checks made after the password's.
pub(crate) fn other_data(own: &Install, theirs: &Install) -> Option<Refusal> {
    if own.sources != theirs.sources {
        Some(Refusal::Sources)
    } else if own.mods != theirs.mods {
        Some(Refusal::Mods)
    } else {
        (own.data != theirs.data).then_some(Refusal::Data)
    }
}

/// Tells whoever is at the other end of `link` they're not let in, and
/// why.
pub fn refuse(link: &mut impl Link, refusal: Refusal) {
    let _ = link.send(encode(&ToClient::Refused(refusal)));
}

/// What `message`, the first from someone greeted, asks to come in as, if
/// it's a join this host can take.
fn joining(message: &[u8]) -> Result<Join, Refusal> {
    if message.len() > LONGEST_HEARD {
        return Err(Refusal::Lost);
    }
    match decode::<Join>(message) {
        Some(join) if join.protocol == PROTOCOL => Ok(join),
        Some(_) => Err(Refusal::Protocol(PROTOCOL)),
        // Another protocol's join may be laid out otherwise, but starts
        // with which it is.
        None => match postcard::take_from_bytes::<u32>(message) {
            Ok((protocol, _)) if protocol != PROTOCOL => Err(Refusal::Protocol(PROTOCOL)),
            _ => Err(Refusal::Lost),
        },
    }
}
