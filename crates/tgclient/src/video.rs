//! Playing the game's Bink videos full screen, with their
//! sound: a campaign's video missions, and those a map's triggers play over
//! the match. What was already playing pauses until it ends, and the pointer
//! is hidden. Esc stops a campaign's video, which counts as its end; over a
//! match it can't be stopped, and keys go on reaching the match, but clicks
//! don't.

use std::time::Duration;

use bevy::asset::RenderAssetUsages;
use bevy::audio::Volume;
use bevy::input::InputSystems;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{CursorOptions, PrimaryWindow};
use tgdata::AudioCategory;
use tgsim::{Command, Scripted};

use crate::sound::{Held, Volumes};
use crate::{Data, Local, Orders, PerMatch, Screen, Sim};

pub struct VideoPlugin;

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        app.init_per_match::<Seen>()
            .add_systems(
                PreUpdate,
                hold_input
                    .after(InputSystems)
                    .run_if(crate::console::closed),
            )
            .add_observer(release)
            .add_systems(Update, (show, hide_pointer))
            .add_systems(Update, play_from_triggers.run_if(in_state(Screen::Match)));
    }
}

/// A video's own sound, which another video starting doesn't pause.
#[derive(Component)]
struct VideoSound;

/// What happens once a video ends.
type Then = Box<dyn FnOnce(&mut World) + Send + Sync>;

/// A video playing.
#[derive(Component)]
pub(crate) struct Playing {
    path: String,
    data: Vec<u8>,
    decoder: bink::VideoDecoder,
    /// How many frames have been drawn.
    drawn: usize,
    frames: usize,
    /// How long each frame shows.
    frame: Duration,
    /// The real time it started.
    started: Option<Duration>,
    image: Handle<Image>,
    sound: Option<Entity>,
    over_match: bool,
    /// What it paused.
    held: Vec<Entity>,
    stopped: bool,
    then: Option<Then>,
}

/// Plays the video at `path`, then runs `then`. A video that can't be read
/// ends at once. Played over the match, it stops when the match ends, and
/// `then` never runs.
pub(crate) fn play(
    world: &mut World,
    path: &str,
    over_match: bool,
    then: impl FnOnce(&mut World) + Send + Sync + 'static,
) {
    match start(world, path, over_match, Box::new(then)) {
        Ok(()) => info!("{path}: playing"),
        Err((e, then)) => {
            warn!("{path}: {e}");
            then(world);
        }
    }
}

fn start(
    world: &mut World,
    path: &str,
    over_match: bool,
    then: Then,
) -> Result<(), (String, Then)> {
    let name = path
        .trim()
        .trim_start_matches(['/', '\\'])
        .replace('\\', "/");
    let Some(data) = world.resource::<Data>().0.read(&name) else {
        return Err(("can't be read".into(), then));
    };
    let video = match bink::Bink::parse(&data) {
        Ok(video) => video,
        Err(e) => return Err((e.to_string(), then)),
    };
    let decoder = match video.video_decoder() {
        Ok(decoder) => decoder,
        Err(e) => return Err((e.to_string(), then)),
    };
    let sound = (!video.audio.is_empty())
        .then(|| sound(&video, path))
        .and_then(|s| match s {
            Ok(wav) => Some(wav),
            Err(e) => {
                warn!("{path}: its sound: {e}");
                None
            }
        });
    let frame = Duration::from_secs_f64(video.fps_den as f64 / video.fps_num as f64);
    let size = Extent3d {
        width: video.width,
        height: video.height,
        depth_or_array_layers: 1,
    };
    let image = Image::new_fill(
        size,
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let image = world.resource_mut::<Assets<Image>>().add(image);
    let aspect = video.width as f32 / video.height as f32;
    let frames = video.frame_count();

    let mut playing =
        world.query_filtered::<(Entity, &AudioSink), (Without<Held>, Without<VideoSound>)>();
    let held: Vec<Entity> = playing
        .iter(world)
        .filter(|(_, sink)| !sink.is_paused())
        .map(|(e, sink)| {
            sink.pause();
            e
        })
        .collect();
    for &e in &held {
        world.entity_mut(e).insert(Held);
    }
    if !held.is_empty() {
        debug!("{path}: {} sounds paused", held.len());
    }

    let loudness = world.resource::<Volumes>().of(AudioCategory::Music);
    let sound = sound.map(|wav| {
        let source = world
            .resource_mut::<Assets<AudioSource>>()
            .add(AudioSource { bytes: wav.into() });
        let mut e = world.spawn((
            VideoSound,
            AudioPlayer::new(source),
            PlaybackSettings::ONCE.with_volume(Volume::Linear(loudness)),
        ));
        if over_match {
            e.insert(DespawnOnExit(Screen::Match));
        }
        e.id()
    });

    let mut screen = world.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::BLACK),
        crate::ui::Covers,
        Hovered::default(),
        GlobalZIndex(match over_match {
            true => crate::ui::layer::MATCH_VIDEO,
            false => crate::ui::layer::VIDEO,
        }),
        Playing {
            path: path.to_string(),
            data,
            decoder,
            drawn: 0,
            frames,
            frame,
            started: None,
            image: image.clone(),
            sound,
            over_match,
            held,
            stopped: false,
            then: Some(then),
        },
    ));
    if over_match {
        screen.insert(DespawnOnExit(Screen::Match));
    }
    let screen = screen.id();
    // At its own shape, as large as the window allows.
    world.spawn((
        ChildOf(screen),
        ImageNode::new(image),
        Node {
            max_width: percent(100),
            max_height: percent(100),
            width: percent(100),
            aspect_ratio: Some(aspect),
            ..default()
        },
    ));
    Ok(())
}

/// The first audio track decoded whole, as a WAV file of 16-bit samples.
fn sound(video: &bink::Bink, path: &str) -> bink::Result<Vec<u8>> {
    let mut decoder = video.audio_decoder(0)?;
    let mut samples = Vec::new();
    for i in 0..video.frame_count() {
        if let Some(packet) = video.frame(i)?.audio[0] {
            // Skipped, as a gap, rather than losing the rest.
            if let Err(e) = decoder.decode(packet, &mut samples) {
                warn!("{path}: frame {i}'s sound: {e}");
            }
        }
    }
    Ok(wav(
        &samples,
        decoder.channels() as u16,
        decoder.sample_rate(),
    ))
}

fn wav(samples: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// While a video plays nothing else hears the mouse, but for what opens
/// over it. A campaign's video takes the keys too, and Esc stops it.
fn hold_input(
    mut playing: Query<(&mut Playing, &Hovered)>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut typed: ResMut<Messages<KeyboardInput>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut scrolled: ResMut<AccumulatedMouseScroll>,
) {
    if playing.is_empty() {
        return;
    }
    // A menu open over a match's video takes the mouse as usual.
    if playing
        .iter()
        .any(|(p, hovered)| !p.over_match || hovered.get())
    {
        buttons.reset_all();
        *scrolled = AccumulatedMouseScroll::default();
    }
    if playing.iter().all(|(p, _)| p.over_match) {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        (playing.iter_mut())
            .filter(|(p, _)| !p.over_match)
            .for_each(|(mut p, _)| p.stopped = true);
    }
    keys.reset_all();
    typed.clear();
}

fn hide_pointer(
    playing: Query<(), With<Playing>>,
    mut windows: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let visible = playing.is_empty();
    for mut cursor in &mut windows {
        if cursor.visible != visible {
            cursor.visible = visible;
        }
    }
}

/// Draws each video's frame for the time, and ends those played out or
/// stopped.
fn show(
    mut playing: Query<(Entity, &mut Playing)>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let now = time.elapsed();
    for (e, mut p) in &mut playing {
        let p = &mut *p;
        let started = *p.started.get_or_insert(now);
        let due = ((now - started).as_secs_f64() / p.frame.as_secs_f64()) as usize + 1;
        let mut latest = None;
        while !p.stopped && p.drawn < due.min(p.frames) {
            let decoded = bink::Bink::parse(&p.data)
                .and_then(|v| v.frame(p.drawn))
                .and_then(|packets| p.decoder.decode(packets.video).map(|f| f.to_rgba()));
            p.drawn += 1;
            match decoded {
                Ok(rgba) => latest = Some(rgba),
                Err(e) => warn!("{}: frame {}: {e}", p.path, p.drawn - 1),
            }
        }
        if let Some(rgba) = latest
            && let Some(mut image) = images.get_mut(&p.image)
        {
            image.data = Some(rgba);
        }
        if p.stopped || due > p.frames {
            info!(
                "{}: {}",
                p.path,
                if p.stopped { "stopped" } else { "ended" }
            );
            if let Some(sound) = p.sound {
                commands.entity(sound).try_despawn();
            }
            commands.entity(e).try_despawn();
            if let Some(then) = p.then.take() {
                commands.queue(then);
            }
        }
    }
}

/// Lets what a video paused go on, however it went: ended, stopped, or
/// gone with the match.
fn release(
    gone: On<Remove<Playing>>,
    playing: Query<&Playing>,
    sinks: Query<(&AudioSink, Option<&crate::sound::Playing>), With<Held>>,
    orders: Option<Res<Orders>>,
    volumes: Res<Volumes>,
    mut commands: Commands,
) {
    let Ok(p) = playing.get(gone.entity) else {
        return;
    };
    debug!("{}: {} sounds go on", p.path, p.held.len());
    // Speech stays still while the match is paused, and music while it's
    // turned all the way down.
    let match_paused = orders.is_some_and(|o| o.paused());
    let music_silent = volumes.of(AudioCategory::Music) <= 0.0;
    for &e in &p.held {
        if let Ok((sink, sound)) = sinks.get(e) {
            let stays = match sound.map(|s| s.category()) {
                Some(AudioCategory::Speech) => match_paused,
                Some(_) => false,
                None => music_silent,
            };
            if !stays {
                sink.play();
            }
            commands.entity(e).remove::<Held>();
        }
    }
}

/// How many of what the triggers have shown were looked at, this match.
#[derive(Resource, Default)]
struct Seen(usize);

/// Plays each video the map's triggers play, and tells them when it ends.
fn play_from_triggers(sim: Res<Sim>, mut seen: ResMut<Seen>, mut commands: Commands) {
    let shown = &sim.0.triggers.shown;
    for s in shown.get(seen.0..).unwrap_or_default() {
        if let Scripted::Cutscene(video) = &s.scripted {
            let video = video.clone();
            commands.queue(move |world: &mut World| {
                let ended = video.clone();
                play(world, &video, true, move |world| tell_ended(world, ended));
            });
        }
    }
    seen.0 = shown.len();
}

fn tell_ended(world: &mut World, video: String) {
    let Some(player) = world.resource::<Local>().0 else {
        return;
    };
    if !world.contains_resource::<Orders>() {
        return;
    }
    world.resource_scope(|world, mut orders: Mut<Orders>| {
        let sim = &world.resource::<Sim>().0;
        // Another player's machine may have said so first.
        _ = orders.give(sim, player, Command::CutsceneEnded { video });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_is_written_as_a_wav_file() {
        let wav = wav(&[0.0, 1.0, -1.0, 0.5], 2, 22050);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 8);
        assert_eq!(
            u32::from_le_bytes(wav[28..32].try_into().unwrap()),
            22050 * 4
        );
        let samples: Vec<i16> = (wav[44..].chunks(2))
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(samples, [0, 32767, -32767, 16383]);
    }
}
