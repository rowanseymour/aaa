//! What a host and a client reach each other over: whole messages, each
//! arriving once and in the order sent, or the link is lost.

use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// The other end has gone, and nothing more will come from or reach it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lost;

/// One end of a link.
pub trait Link {
    /// Sends `message` to the other end, without waiting for it to get
    /// there.
    fn send(&mut self, message: Vec<u8>) -> Result<(), Lost>;

    /// The next message from the other end, if one has come.
    fn receive(&mut self) -> Result<Option<Vec<u8>>, Lost>;

    /// How long a message takes to get to the other end and back, as far
    /// as it's been measured, where it's worth measuring.
    fn round_trip(&self) -> Option<Duration> {
        None
    }

    /// The share of what's been sent over it that was lost on the way,
    /// from 0 to 1, as far as it's been measured, where it's worth
    /// measuring.
    fn loss(&self) -> Option<f32> {
        None
    }

    /// Where the other end's messages come from, where that's an address
    /// other machines can reach it at too.
    fn address(&self) -> Option<SocketAddr> {
        None
    }

    /// How long since the other end was last heard from, for a link kept
    /// alive by a thread of its own: that goes on hearing it while the
    /// other end's game is too busy to say anything, as one loading or
    /// playing a long frame is.
    fn silent(&self) -> Option<Duration> {
        None
    }
}

impl<L: Link + ?Sized> Link for Box<L> {
    fn send(&mut self, message: Vec<u8>) -> Result<(), Lost> {
        (**self).send(message)
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Lost> {
        (**self).receive()
    }

    fn round_trip(&self) -> Option<Duration> {
        (**self).round_trip()
    }

    fn loss(&self) -> Option<f32> {
        (**self).loss()
    }

    fn address(&self) -> Option<SocketAddr> {
        (**self).address()
    }

    fn silent(&self) -> Option<Duration> {
        (**self).silent()
    }
}

/// Whether the other end of `link`, which its user last heard from at
/// `heard`, has by `now` gone `long` unheard, its link not having heard
/// it either.
pub(crate) fn unheard(link: &impl Link, heard: Instant, now: Instant, long: Duration) -> bool {
    now >= heard + long && link.silent().is_none_or(|silent| silent >= long)
}

/// How long, in whole milliseconds, a message takes over `link` to the
/// other end and back, where that's measured.
pub(crate) fn ping(link: &impl Link) -> Option<u32> {
    let millis = link.round_trip()?.as_millis();
    Some(u32::try_from(millis).unwrap_or(u32::MAX))
}

/// How much of what's sent over `link` is lost, as a percentage, where
/// that's measured.
pub(crate) fn packet_loss(link: &impl Link) -> Option<f32> {
    link.loss().map(|share| share.clamp(0.0, 1.0) * 100.0)
}

/// An end of a link to another part of the same program.
#[derive(Debug)]
pub struct Local {
    /// Where it says the other end is, if anywhere.
    at: Option<SocketAddr>,
    to: Sender<Vec<u8>>,
    /// Behind a lock only so that an end can be shared between threads,
    /// which a receiver alone can't be; it's never waited for.
    from: Mutex<Receiver<Vec<u8>>>,
}

/// The two ends of a link within the program.
pub fn pair() -> (Local, Local) {
    let (to_b, from_a) = mpsc::channel();
    let (to_a, from_b) = mpsc::channel();
    let a = Local {
        at: None,
        to: to_b,
        from: Mutex::new(from_b),
    };
    let b = Local {
        at: None,
        to: to_a,
        from: Mutex::new(from_a),
    };
    (a, b)
}

impl Local {
    /// The same end, saying the other end is at `at`, as though it were
    /// another machine: for tests of what machines do with addresses.
    pub fn at(self, at: SocketAddr) -> Local {
        Local {
            at: Some(at),
            ..self
        }
    }
}

impl Link for Local {
    fn address(&self) -> Option<SocketAddr> {
        self.at
    }

    fn send(&mut self, message: Vec<u8>) -> Result<(), Lost> {
        self.to.send(message).map_err(|_| Lost)
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Lost> {
        let from = self.from.get_mut().unwrap_or_else(|e| e.into_inner());
        match from.try_recv() {
            Ok(message) => Ok(Some(message)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Lost),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_cross_in_order_until_an_end_goes() {
        let (mut a, mut b) = pair();
        assert_eq!(b.receive(), Ok(None));
        a.send(vec![1]).unwrap();
        a.send(vec![2, 3]).unwrap();
        b.send(vec![4]).unwrap();
        assert_eq!(b.receive(), Ok(Some(vec![1])));
        assert_eq!(b.receive(), Ok(Some(vec![2, 3])));
        assert_eq!(a.receive(), Ok(Some(vec![4])));
        drop(a);
        // What was sent before it went still arrives.
        assert_eq!(b.send(vec![5]), Err(Lost));
        assert_eq!(b.receive(), Err(Lost));
    }
}
