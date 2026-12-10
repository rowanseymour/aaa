//! Sending the file chosen in a game being set up to a machine without
//! it: the host's end hands it out a part at a time as the parts before
//! are answered, and the receiving end puts it back together.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// The most bytes of a file one message carries.
const PART: usize = 32 * 1024;

/// How many bytes the host sends ahead of what's been answered, so a
/// file goes as fast as the link answers without filling it.
const AHEAD: u64 = 8 * PART as u64;

/// What a machine has of the file chosen, as it compares its own copy
/// with the host's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Holding {
    /// The same as the host's.
    Same,
    /// None at all, so it can be sent one.
    Missing,
    /// One different from the host's, which it has to give up to be sent
    /// the host's.
    Different,
}

/// A number the same for files with the same bytes, and all but surely
/// different for any others: FNV-1a, which is fixed for good.
pub fn sum(bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Whether a file by this name may be sent: never one whose name climbs
/// out of the folder it's put in.
pub fn sendable(name: &str) -> bool {
    !name.contains("..")
}

/// A part of a file the host is sending.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// The file's name in the game's data, and its [`sum`].
    pub name: String,
    pub sum: u64,
    /// How many bytes the whole file is, and where in it this part goes.
    pub size: u64,
    pub at: u64,
    pub bytes: Vec<u8>,
}

/// The host's end of sending a file to one machine.
#[derive(Debug, Clone)]
pub(crate) struct Outgoing {
    name: String,
    sum: u64,
    file: Arc<Vec<u8>>,
    /// How much has been sent, and how much the other end has said it has.
    sent: u64,
    had: u64,
}

impl Outgoing {
    pub(crate) fn new(name: String, file: Arc<Vec<u8>>) -> Outgoing {
        Outgoing {
            sum: sum(&file),
            name,
            file,
            sent: 0,
            had: 0,
        }
    }

    fn size(&self) -> u64 {
        self.file.len() as u64
    }

    /// The parts to send now: those that keep it no further ahead of what
    /// the other end has than it goes.
    pub(crate) fn parts(&mut self) -> Vec<Part> {
        let mut parts = Vec::new();
        while self.sent < self.size() && self.sent - self.had < AHEAD {
            let at = self.sent as usize;
            let end = (at + PART).min(self.file.len());
            parts.push(Part {
                name: self.name.clone(),
                sum: self.sum,
                size: self.size(),
                at: self.sent,
                bytes: self.file[at..end].to_vec(),
            });
            self.sent = end as u64;
        }
        parts
    }

    /// Takes the other end's word that it has the first `upto` bytes of
    /// the file whose sum is `sum`.
    pub(crate) fn had(&mut self, sum: u64, upto: u64) {
        if sum == self.sum {
            self.had = self.had.max(upto.min(self.sent));
        }
    }

    /// The share of it the other end has, as a whole percentage, rounded
    /// down.
    pub(crate) fn percent(&self) -> u8 {
        match self.size() {
            0 => 100,
            size => (self.had * 100 / size) as u8,
        }
    }

    /// Whether the other end has it all.
    pub(crate) fn done(&self) -> bool {
        self.had == self.size()
    }
}

/// The receiving end of a file being sent.
#[derive(Debug, Clone, Default)]
pub(crate) struct Incoming {
    name: String,
    sum: u64,
    size: u64,
    bytes: Vec<u8>,
}

impl Incoming {
    /// Takes `part` in, returning how many bytes of its file it then has,
    /// to answer with, if it came where it was due; and the whole file, by
    /// name, once it has come and its sum is right. A part of another file
    /// than it was taking in starts that one afresh.
    pub(crate) fn take(&mut self, part: Part) -> (Option<u64>, Option<(String, Vec<u8>)>) {
        let other = part.sum != self.sum || part.name != self.name || part.size != self.size;
        if other || part.at == 0 {
            *self = Incoming {
                name: part.name.clone(),
                sum: part.sum,
                size: part.size,
                bytes: Vec::new(),
            };
        }
        let fits = part.at + part.bytes.len() as u64 <= self.size;
        if part.at != self.bytes.len() as u64 || !fits {
            return (None, None);
        }
        self.bytes.extend_from_slice(&part.bytes);
        let had = self.bytes.len() as u64;
        if had < self.size {
            return (Some(had), None);
        }
        let whole = std::mem::take(self);
        match sum(&whole.bytes) == whole.sum {
            true => (Some(had), Some((whole.name, whole.bytes))),
            false => {
                log::warn!("{} arrived unlike the host's, so it's let go", whole.name);
                (Some(had), None)
            }
        }
    }

    /// Lets go of what it's taken in of any file but `name`.
    pub(crate) fn only(&mut self, name: &str) {
        if self.name != name {
            *self = Incoming::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(len: usize) -> Arc<Vec<u8>> {
        Arc::new((0..len).map(|i| (i * 7 % 251) as u8).collect())
    }

    #[test]
    fn a_file_goes_a_window_ahead_of_what_is_answered_and_arrives_whole() {
        let file = file(PART * 20 + 5);
        let mut out = Outgoing::new("Maps/A.rmp".into(), file.clone());
        let mut inc = Incoming::default();
        let mut arrived = None;
        let mut rounds = 0;
        while arrived.is_none() {
            let parts = out.parts();
            assert!(
                parts.len() as u64 <= AHEAD / PART as u64,
                "no further ahead"
            );
            assert!(!parts.is_empty(), "nothing stalls");
            for part in parts {
                let (had, whole) = inc.take(part);
                out.had(sum(&file), had.unwrap());
                arrived = arrived.or(whole);
            }
            rounds += 1;
        }
        assert_eq!(arrived, Some(("Maps/A.rmp".into(), file.to_vec())));
        assert!(out.done() && out.percent() == 100 && out.parts().is_empty());
        assert_eq!(rounds, 3);
    }

    #[test]
    fn the_share_had_is_rounded_down() {
        let mut out = Outgoing::new("a".into(), file(PART * 3));
        out.parts();
        out.had(sum(&file(PART * 3)), PART as u64);
        assert_eq!(out.percent(), 33);
        // Word of another file, or of more than was sent, counts for nothing
        // past what was.
        out.had(1, PART as u64 * 2);
        assert_eq!(out.percent(), 33);
        out.had(sum(&file(PART * 3)), u64::MAX);
        assert!(out.done());
        assert_eq!(Outgoing::new("a".into(), file(0)).percent(), 100);
    }

    #[test]
    fn a_part_out_of_place_or_of_another_file_is_not_taken_on() {
        let file = file(PART * 2);
        let mut out = Outgoing::new("a".into(), file.clone());
        let parts = out.parts();
        let mut inc = Incoming::default();
        // The second before the first.
        assert_eq!(inc.take(parts[1].clone()), (None, None));
        assert_eq!(inc.take(parts[0].clone()).0, Some(PART as u64));
        // Another file's first part starts that one.
        let other = Part {
            name: "b".into(),
            sum: sum(b"xy"),
            size: 2,
            at: 0,
            bytes: b"xy".to_vec(),
        };
        assert_eq!(
            inc.take(other),
            (Some(2), Some(("b".into(), b"xy".to_vec())))
        );
        // One whose bytes don't come to its sum is let go.
        let bad = Part {
            name: "c".into(),
            sum: 3,
            size: 1,
            at: 0,
            bytes: vec![0],
        };
        assert_eq!(inc.take(bad), (Some(1), None));
    }

    #[test]
    fn only_names_climbing_out_of_their_folder_are_never_sent() {
        assert!(sendable("Maps/(2v2)Berlin.rmp"));
        assert!(!sendable("Maps/../autoexec.txt"));
        assert!(!sendable("Maps/a..rmp"));
    }
}
