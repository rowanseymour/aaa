//! Decoder for Bink 1 video files (`.bik`), ported from FFmpeg.
//!
//! A file is a header, a table of where each frame starts, then the frames.
//! All values are little-endian:
//!
//! ```text
//! header  "BIK" and a revision letter, u32 file size - 8, u32 frame count,
//!         u32 largest frame size, u32 (unused), u32 width, u32 height,
//!         u32 frame rate numerator, u32 denominator, u32 video flags,
//!         u32 audio track count, [revision k: u32 unused]
//! audio   per track: u32 largest decoded size;
//!         then per track: u16 sample rate, u16 flags;
//!         then per track: u32 track id
//! index   u32 offset per frame, then the file's size; bit 0 marks a keyframe
//! frame   per audio track: u32 size and that many bytes of packet, which
//!         starts with u32 decoded size in bytes; then the video packet
//! ```
//!
//! [`Bink::parse`] reads the container, [`VideoDecoder`] and [`AudioDecoder`]
//! the packets. The format and codecs are described at
//! <https://wiki.multimedia.cx/index.php/Bink_Container>.
//!
//! Not supported: revision `b`, audio's older RDFT coding, and files with
//! more than two audio channels in a track.

mod audio;
mod bits;
mod tables;
mod video;

pub use audio::AudioDecoder;
pub use video::{Frame, Plane, VideoDecoder};

use std::fmt;

const MAX_FRAMES: u32 = 1_000_000;
const MAX_AUDIO_TRACKS: u32 = 256;
const MAX_WIDTH: u32 = 7680;
const MAX_HEIGHT: u32 = 4800;

const VIDEO_ALPHA: u32 = 0x0010_0000;
const AUDIO_STEREO: u16 = 0x2000;
const AUDIO_DCT: u16 = 0x1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The file isn't a Bink 1 file this decoder reads.
    Unsupported(String),
    /// The file or a packet is cut short or inconsistent.
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Unsupported(why) => write!(f, "unsupported Bink file: {why}"),
            Error::Invalid(why) => write!(f, "invalid Bink data: {why}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn invalid<T>(why: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(why.into()))
}

/// A video's header, frame table and the bytes they refer to.
#[derive(Debug, Clone)]
pub struct Bink<'a> {
    /// The letter after "BIK".
    pub revision: u8,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub has_alpha: bool,
    pub audio: Vec<AudioTrack>,
    frames: Vec<FrameEntry>,
    data: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioTrack {
    pub id: u32,
    pub sample_rate: u32,
    pub channels: u32,
    /// Coded with a DCT rather than the older RDFT.
    pub dct: bool,
}

#[derive(Debug, Clone, Copy)]
struct FrameEntry {
    start: usize,
    end: usize,
    keyframe: bool,
}

/// One frame's packets.
#[derive(Debug, Clone)]
pub struct Packets<'a> {
    /// Per audio track, its packet in this frame if it has one.
    pub audio: Vec<Option<&'a [u8]>>,
    pub video: &'a [u8],
    pub keyframe: bool,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn u32(&mut self) -> Result<u32> {
        let bytes = self
            .data
            .get(self.pos..self.pos + 4)
            .ok_or(Error::Invalid("header cut short".into()))?;
        self.pos += 4;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn u16(&mut self) -> Result<u16> {
        let bytes = self
            .data
            .get(self.pos..self.pos + 2)
            .ok_or(Error::Invalid("header cut short".into()))?;
        self.pos += 2;
        Ok(u16::from_le_bytes(bytes.try_into().unwrap()))
    }
}

impl<'a> Bink<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let mut r = Reader { data, pos: 0 };
        let tag = r.u32()?.to_le_bytes();
        if &tag[..3] != b"BIK" {
            return Err(Error::Unsupported(format!(
                "signature {:?}",
                String::from_utf8_lossy(&tag)
            )));
        }
        let revision = tag[3];
        if !matches!(revision, b'c'..=b'k') {
            return Err(Error::Unsupported(format!(
                "revision {:?}",
                revision as char
            )));
        }
        let file_size = r.u32()? as usize + 8;
        let frame_count = r.u32()?;
        if frame_count > MAX_FRAMES {
            return invalid(format!("{frame_count} frames"));
        }
        if r.u32()? as usize > file_size {
            return invalid("largest frame is larger than the file");
        }
        r.u32()?;
        let (width, height) = (r.u32()?, r.u32()?);
        if width == 0 || width > MAX_WIDTH || height == 0 || height > MAX_HEIGHT {
            return invalid(format!("size {width}x{height}"));
        }
        let (fps_num, fps_den) = (r.u32()?, r.u32()?);
        if fps_num == 0 || fps_den == 0 {
            return invalid(format!("frame rate {fps_num}/{fps_den}"));
        }
        let video_flags = r.u32()?;
        let track_count = r.u32()?;
        if track_count > MAX_AUDIO_TRACKS {
            return invalid(format!("{track_count} audio tracks"));
        }
        if revision == b'k' {
            r.u32()?;
        }

        for _ in 0..track_count {
            r.u32()?;
        }
        let mut audio = Vec::new();
        for _ in 0..track_count {
            let sample_rate = r.u16()? as u32;
            if sample_rate == 0 {
                return invalid("audio at 0 Hz");
            }
            let flags = r.u16()?;
            audio.push(AudioTrack {
                id: 0,
                sample_rate,
                channels: if flags & AUDIO_STEREO != 0 { 2 } else { 1 },
                dct: flags & AUDIO_DCT != 0,
            });
        }
        for track in &mut audio {
            track.id = r.u32()?;
        }

        let mut frames = Vec::with_capacity(frame_count as usize);
        let mut next = r.u32()?;
        for i in 0..frame_count {
            let start = next;
            next = if i + 1 == frame_count {
                file_size as u32
            } else {
                r.u32()?
            };
            let (start_pos, end_pos) = ((start & !1) as usize, (next & !1) as usize);
            if end_pos <= start_pos || end_pos > data.len() {
                return invalid(format!("frame {i} runs from {start_pos} to {end_pos}"));
            }
            frames.push(FrameEntry {
                start: start_pos,
                end: end_pos,
                keyframe: i == 0 || start & 1 != 0,
            });
        }

        Ok(Bink {
            revision,
            width,
            height,
            fps_num,
            fps_den,
            has_alpha: video_flags & VIDEO_ALPHA != 0,
            audio,
            frames,
            data,
        })
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The packets of frame `index`.
    pub fn frame(&self, index: usize) -> Result<Packets<'a>> {
        let entry = self
            .frames
            .get(index)
            .ok_or(Error::Invalid(format!("no frame {index}")))?;
        let mut pos = entry.start;
        let mut audio = Vec::with_capacity(self.audio.len());
        for _ in &self.audio {
            let mut r = Reader {
                data: &self.data[..entry.end],
                pos,
            };
            let size = r.u32()? as usize;
            pos = r.pos;
            if size > entry.end - pos {
                return invalid(format!("frame {index}'s audio runs past the frame"));
            }
            audio.push((size >= 4).then(|| &self.data[pos..pos + size]));
            pos += size;
        }
        Ok(Packets {
            audio,
            video: &self.data[pos..entry.end],
            keyframe: entry.keyframe,
        })
    }

    pub fn video_decoder(&self) -> Result<VideoDecoder> {
        VideoDecoder::new(self.revision, self.width, self.height, self.has_alpha)
    }

    pub fn audio_decoder(&self, track: usize) -> Result<AudioDecoder> {
        let track = self
            .audio
            .get(track)
            .ok_or(Error::Invalid(format!("no audio track {track}")))?;
        AudioDecoder::new(track)
    }
}
