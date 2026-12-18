//! How long a match's ticks take, part by part, for finding what's slow.
//! Measuring changes nothing in the match, so copies timed differently
//! still play out the same.
//!
//! A [`PerfFile`] keeps what's measured as JSON lines, one object a line:
//!
//! - one for each tick a copy of the match played: `copy`, which copy it
//!   is (`game` for the game's own, `host` for a host's); `steps`, how
//!   many steps that copy had played once it was done; `tick_ms`, how long
//!   it took; `thinking_ms`, how long computer players thought about that
//!   copy since its tick before; and `parts`, how long each part of the
//!   tick took, by name, in the order it played them.
//! - where there are frames, a tick's line also has its frame's: `frame`,
//!   counted from 1; `frame_ms`, how long it took in real time; and
//!   `frame_ticks`, how many ticks the game's copy played in it, more than
//!   one being the sim catching up. A frame playing none has a line of
//!   just those.
//!
//! Times are in milliseconds. `pandas.read_json(path, lines=True)` reads
//! it, and `pandas.json_normalize` spreads `parts` out into columns.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

/// How often a [`PerfFile`] writes out what it's been given, so a run that
/// crashes or hangs still leaves most of what it measured.
const FLUSHED: Duration = Duration::from_secs(1);

/// A tick a world played, while its [`Timings`] were recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    /// Steps the world had played once it was done.
    pub steps: u64,
    pub took: Duration,
    /// Each part, in the order the tick played them.
    pub parts: Vec<(&'static str, Duration)>,
    /// How long computer players thought about the world since its tick
    /// before.
    pub thinking: Duration,
}

/// How long a world's ticks have taken while it's [recording]: the ticks
/// played since they were last [taken].
///
/// A world cloned from another starts without them, and not recording.
///
/// [recording]: Timings::recording
/// [taken]: Timings::take
#[derive(Debug, Default)]
pub struct Timings {
    /// Whether ticks are kept, for something to take them; otherwise
    /// nothing is.
    pub recording: bool,
    /// The parts of the tick being played so far.
    playing: Vec<(&'static str, Duration)>,
    /// The computer players' thinking since the last tick.
    thinking: Duration,
    ticks: Vec<Tick>,
}

impl Clone for Timings {
    fn clone(&self) -> Self {
        Timings::default()
    }
}

impl Timings {
    /// The ticks played since this was last called.
    pub fn take(&mut self) -> Vec<Tick> {
        std::mem::take(&mut self.ticks)
    }

    /// Takes the part `name` of a tick as having run since `began`.
    pub(crate) fn part(&mut self, name: &'static str, began: Instant) {
        if !self.recording {
            return;
        }
        let took = began.elapsed();
        match self.playing.iter_mut().find(|(n, _)| *n == name) {
            Some((_, total)) => *total += took,
            None => self.playing.push((name, took)),
        }
    }

    /// Takes a whole tick, after which the world had played `steps`, as
    /// having run since `began`.
    pub(crate) fn tick(&mut self, began: Instant, steps: u64) {
        if !self.recording {
            return;
        }
        let parts = self.playing.len();
        self.ticks.push(Tick {
            steps,
            took: began.elapsed(),
            parts: std::mem::replace(&mut self.playing, Vec::with_capacity(parts)),
            thinking: std::mem::take(&mut self.thinking),
        });
    }

    /// Takes the computer players as having thought since `began`.
    pub fn thought(&mut self, began: Instant) {
        if self.recording {
            self.thinking += began.elapsed();
        }
    }
}

/// A frame of a program that shows the match, as a [`PerfFile`] keeps it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Counted from 1.
    pub number: u64,
    /// In real time.
    pub took: Duration,
    /// How many ticks the game's copy of the match played in it.
    pub ticks: usize,
}

/// Where what's measured is kept, as the [module](self) says.
///
/// Lines are written out whole, now and then and when it's dropped, so a
/// run that ends with no warning leaves no line half written.
pub struct PerfFile<W: Write = File> {
    out: W,
    flushed: Instant,
    /// Whole lines not yet written out.
    pending: String,
}

impl PerfFile {
    pub fn create(path: &Path) -> io::Result<Self> {
        Ok(PerfFile::new(File::create(path)?))
    }
}

impl<W: Write> PerfFile<W> {
    pub fn new(out: W) -> Self {
        PerfFile {
            out,
            flushed: Instant::now(),
            pending: String::new(),
        }
    }

    /// Keeps the ticks a copy of the match played, in `frame` if there's
    /// one.
    pub fn ticks(&mut self, copy: &str, frame: Option<&Frame>, ticks: &[Tick]) {
        for tick in ticks {
            let line = &mut self.pending;
            line.push('{');
            if let Some(frame) = frame {
                frame_fields(line, frame);
                line.push(',');
            }
            _ = write!(
                line,
                r#""copy":"{copy}","steps":{},"tick_ms":{},"thinking_ms":{},"parts":{{"#,
                tick.steps,
                ms(tick.took),
                ms(tick.thinking)
            );
            for (i, (name, took)) in tick.parts.iter().enumerate() {
                let comma = if i == 0 { "" } else { "," };
                _ = write!(line, r#"{comma}"{name}":{}"#, ms(*took));
            }
            line.push_str("}}\n");
        }
    }

    /// Keeps a frame in which no copy of the match played a tick.
    pub fn frame(&mut self, frame: &Frame) {
        self.pending.push('{');
        frame_fields(&mut self.pending, frame);
        self.pending.push_str("}\n");
    }

    /// Writes out what it's been given, if it's been a while.
    pub fn now_and_then(&mut self) -> io::Result<()> {
        if self.flushed.elapsed() >= FLUSHED {
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.flushed = Instant::now();
        let written = self.out.write_all(self.pending.as_bytes());
        self.pending.clear();
        written.and_then(|()| self.out.flush())
    }
}

impl<W: Write> Drop for PerfFile<W> {
    fn drop(&mut self) {
        _ = self.flush();
    }
}

fn frame_fields(line: &mut String, frame: &Frame) {
    _ = write!(
        line,
        r#""frame":{},"frame_ms":{},"frame_ticks":{}"#,
        frame.number,
        ms(frame.took),
        frame.ticks
    );
}

/// In milliseconds, to the nanosecond.
fn ms(d: Duration) -> f64 {
    d.as_nanos() as f64 / 1e6
}

/// Plays `world.part(args)`, a part of a tick, timing it.
macro_rules! timed {
    ($world:ident . $part:ident ( $($arg:expr),* )) => {{
        #[cfg(feature = "trace")]
        let _span = tracing::info_span!(stringify!($part)).entered();
        let began = std::time::Instant::now();
        let out = $world.$part($($arg),*);
        $world.timings.part(stringify!($part), began);
        out
    }};
}
pub(crate) use timed;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_kept_part_by_part_only_while_recording() {
        let mut t = Timings::default();
        t.part("move", Instant::now());
        t.tick(Instant::now(), 1);
        assert!(t.take().is_empty());
        t.recording = true;
        for steps in 2..4 {
            let began = Instant::now();
            t.thought(began);
            t.part("move", began);
            t.part("fight", began);
            t.part("move", began);
            t.tick(began, steps);
        }
        let ticks = t.take();
        let names: Vec<Vec<_>> = (ticks.iter())
            .map(|t| t.parts.iter().map(|(n, _)| *n).collect())
            .collect();
        assert_eq!(names, [["move", "fight"], ["move", "fight"]]);
        assert_eq!(ticks.iter().map(|t| t.steps).collect::<Vec<_>>(), [2, 3]);
        assert!(t.take().is_empty());
        assert!(!t.clone().recording);
    }

    #[test]
    fn a_world_times_its_ticks_without_changing_how_they_play() {
        let mut timed = crate::testing::skirmish();
        let mut untimed = timed.clone();
        timed.timings.recording = true;
        for _ in 0..5 {
            timed.tick();
            untimed.tick();
        }
        assert_eq!(timed.hash(), untimed.hash());
        let ticks = timed.timings.take();
        assert_eq!(ticks.len(), 5);
        assert_eq!(ticks[4].steps, timed.steps);
        assert!(ticks[0].parts.iter().any(|(n, _)| *n == "travel"));
        assert!(untimed.timings.take().is_empty());
    }

    #[test]
    fn a_perf_file_has_a_line_for_each_tick_and_idle_frame() {
        let tick = Tick {
            steps: 7,
            took: Duration::from_micros(1500),
            parts: vec![
                ("travel", Duration::from_micros(250)),
                ("look", Duration::ZERO),
            ],
            thinking: Duration::from_millis(2),
        };
        let frame = Frame {
            number: 3,
            took: Duration::from_millis(16),
            ticks: 1,
        };
        let mut out = Vec::new();
        let mut file = PerfFile::new(&mut out);
        file.ticks("host", Some(&frame), std::slice::from_ref(&tick));
        file.ticks("game", None, &[tick]);
        file.frame(&Frame { ticks: 0, ..frame });
        drop(file);
        let written = String::from_utf8(out).unwrap();
        let lines: Vec<_> = written.lines().collect();
        assert_eq!(
            lines,
            [
                r#"{"frame":3,"frame_ms":16,"frame_ticks":1,"copy":"host","steps":7,"tick_ms":1.5,"thinking_ms":2,"parts":{"travel":0.25,"look":0}}"#,
                r#"{"copy":"game","steps":7,"tick_ms":1.5,"thinking_ms":2,"parts":{"travel":0.25,"look":0}}"#,
                r#"{"frame":3,"frame_ms":16,"frame_ticks":0}"#,
            ]
        );
    }
}
