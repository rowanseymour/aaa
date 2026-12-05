# bink

A Rust library and command-line tool for decoding Bink 1 video files (`.bik`),
such as the videos of **Axis & Allies (2004)**: their pictures as YUV 4:2:0 and
their sound as 32-bit float samples.

## Command line

```sh
bink info AlliesIntro.bik
```

Run `bink` with no arguments for usage. Extract the game's videos first with
`tgck extract Video.rwd out/`.

## Library

```rust
let data = std::fs::read("AlliesIntro.bik")?;
let video = bink::Bink::parse(&data)?;
let mut pictures = video.video_decoder()?;
let mut sound = video.audio_decoder(0)?;
let mut samples = Vec::new();
for i in 0..video.frame_count() {
    let packets = video.frame(i)?;
    let frame = pictures.decode(packets.video)?;
    if let Some(packet) = packets.audio[0] {
        sound.decode(packet, &mut samples)?;
    }
}
```

## Licence

This crate is a port of FFmpeg's Bink demuxer and decoders
(`libavformat/bink.c`, `libavcodec/bink.c`, `binkdsp.c`, `binkdata.h` and
`binkaudio.c`), by Konstantin Shishkov, Peter Ross, Daniel Verkamp and
FFmpeg's other contributors. FFmpeg licenses them under the GNU LGPL 2.1 or
later, whose section 3 allows them to be used under the GNU GPL instead. This
crate is under the GPL 3 or later, like the rest of this project.
