use std::fs;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

use bink::Bink;

const USAGE: &str = "usage:
  bink info  <file.bik>                     header, frames and audio tracks
  bink video <file.bik> <out.yuv>           every frame as raw YUV 4:2:0 (alpha dropped)
  bink audio <file.bik> <track> <out.f32>   a track as raw interleaved 32-bit floats";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["info", path] => info(path),
        ["video", path, out] => video(path, out),
        ["audio", path, track, out] => match track.parse() {
            Ok(track) => audio(path, track, out),
            Err(_) => Err(format!("bad track {track:?}").into()),
        },
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bink: {e}");
            ExitCode::FAILURE
        }
    }
}

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn info(path: &str) -> Result {
    let data = fs::read(path)?;
    let bink = Bink::parse(&data)?;
    println!(
        "revision {}, {}x{}{}, {} frames at {}/{} fps",
        bink.revision as char,
        bink.width,
        bink.height,
        if bink.has_alpha { " with alpha" } else { "" },
        bink.frame_count(),
        bink.fps_num,
        bink.fps_den
    );
    for track in &bink.audio {
        println!(
            "audio track {}: {} Hz, {} channel(s), {}",
            track.id,
            track.sample_rate,
            track.channels,
            if track.dct { "DCT" } else { "RDFT" }
        );
    }
    Ok(())
}

fn video(path: &str, out: &str) -> Result {
    let data = fs::read(path)?;
    let bink = Bink::parse(&data)?;
    let mut decoder = bink.video_decoder()?;
    let mut out = BufWriter::new(fs::File::create(out)?);
    for i in 0..bink.frame_count() {
        let frame = decoder
            .decode(bink.frame(i)?.video)
            .map_err(|e| format!("frame {i}: {e}"))?;
        for plane in [&frame.y, &frame.u, &frame.v] {
            for row in plane.rows() {
                out.write_all(row)?;
            }
        }
    }
    Ok(out.flush()?)
}

fn audio(path: &str, track: usize, out: &str) -> Result {
    let data = fs::read(path)?;
    let bink = Bink::parse(&data)?;
    let mut decoder = bink.audio_decoder(track)?;
    let mut samples = Vec::new();
    for i in 0..bink.frame_count() {
        if let Some(packet) = bink.frame(i)?.audio[track] {
            decoder
                .decode(packet, &mut samples)
                .map_err(|e| format!("frame {i}: {e}"))?;
        }
    }
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    Ok(fs::write(out, bytes)?)
}
