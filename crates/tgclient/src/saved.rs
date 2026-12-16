//! The options chosen, kept between runs in a TOML file of this project's
//! own rather than the original game's, whose options are for itself.
//!
//! Only what the player changes is written: an option given on the command
//! line, or never changed, is left as the file has it, so the game's own
//! choice still applies where the file says nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::{
    Monitor, MonitorSelection, PrimaryMonitor, PrimaryWindow, RawHandleWrapper, WindowPosition,
    WindowResized,
};
use bevy::winit::WINIT_WINDOWS;
use serde::{Deserialize, Serialize};

use crate::confirm::Confirming;
use crate::effects::{DamageNumbers, ObjectNames};
use crate::hud::Hud;
use crate::lan::Made;
use crate::messages::LogSettings;
use crate::options::{
    AntiAliasing, Display, Options, Page, WindowedSize, fitting, on_wayland, room, size_of,
};
use crate::scrolling::{CameraRotation, CameraZoom, ScrollSpeed};
use crate::sound::{Channel, Sounds, Volumes};
use crate::subtitles::Subtitles;
use crate::supply::Border;
use crate::times::Elapsed;
use crate::ui::Tooltips;
use crate::ui_scale::{UI_SCALES, UiScaleSetting};
use crate::{Nickname, NicknameSet};

/// The options file's name, in the program's own folder for its
/// configuration.
const FILE: &str = "options.toml";

/// Where `program`'s options are kept, if the platform has somewhere.
pub fn default_path(program: &str) -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("", "", program)?;
    Some(dirs.config_dir().join(FILE))
}

/// A user folder for one run only, so a run for testing has somewhere to
/// keep options, campaign progress and saves without touching the
/// player's. It's removed as the run ends.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(program: &str) -> Scratch {
        let folder = std::env::temp_dir().join(format!("{program}-run-{}", std::process::id()));
        // Left by an earlier run that had this process's number.
        let _ = std::fs::remove_dir_all(&folder);
        Scratch(folder)
    }

    /// Where its options file goes, which the rest of the user folder is
    /// kept beside.
    pub(crate) fn options(&self) -> PathBuf {
        self.0.join(FILE)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The options the file holds, each unset where it says nothing.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Chosen {
    pub nickname: Option<String>,
    pub hotkeys: Option<String>,
    pub supply_border: Option<bool>,
    pub elapsed_game_time: Option<bool>,
    pub object_names: Option<bool>,
    pub damage_numbers: Option<bool>,
    pub camera_rotation: Option<bool>,
    /// How fast the view scrolls at its fastest.
    pub camera_scroll_speed: Option<f32>,
    /// The zoom the view was last asked to be at.
    pub camera_zoom: Option<f32>,
    pub tooltips: Option<bool>,
    pub confirmation_dialogs: Option<bool>,
    pub display: Option<Display>,
    /// The window's size while windowed.
    pub resolution: Option<[u32; 2]>,
    /// Where the window is, in physical pixels, which also says the screen
    /// it takes in borderless or fullscreen.
    pub position: Option<[i32; 2]>,
    pub anti_aliasing: Option<AntiAliasing>,
    pub ui_scale: Option<f32>,
    pub hud: Option<Hud>,
    pub subtitles: Option<bool>,
    #[serde(skip_serializing_if = "unset")]
    pub message_log: LogKept,
    /// The notification switches' settings, by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub notifications: BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "unset")]
    pub volume: Levels,
    #[serde(skip_serializing_if = "unset")]
    pub sounds: Switches,
    #[serde(skip_serializing_if = "unset")]
    pub lan: Lan,
    #[serde(skip_serializing_if = "unset")]
    pub random_map: RandomMaps,
    #[serde(skip_serializing_if = "unset")]
    pub lobby: LobbiesKept,
    #[serde(skip_serializing_if = "unset")]
    pub campaigns: CampaignsKept,
    #[serde(skip_serializing_if = "unset")]
    pub last_saves: SavesKept,
}

impl Chosen {
    /// Has `log` as kept, as far as the options allow.
    fn log(&self, log: &mut LogSettings) {
        if let Some(lines) = self.message_log.lines {
            log.lines = lines;
        }
        if let Some(ms) = self.message_log.fade_ms {
            log.fade_ms = ms as f32;
        }
        for (setting, on) in &self.notifications {
            // Only those the game has switches for.
            if let Some(set) = log.switched.get_mut(setting) {
                *set = *on;
            }
        }
        *log = log.clone().clamped();
    }
}

/// How the message log shows its lines.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct LogKept {
    pub lines: Option<usize>,
    pub fade_ms: Option<u32>,
}

/// What the campaign screen remembers.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct CampaignsKept {
    /// The campaign last chosen, by id.
    pub last: Option<String>,
    pub dependencies_waived: Option<bool>,
}

/// The save last saved or loaded of each kind, by its whole path, which
/// the Load dialog selects as it opens ([saved-games#load-dialog]).
///
/// [saved-games#load-dialog]: ../../../docs/spec/saved-games.toml
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct SavesKept {
    pub single_map: Option<PathBuf>,
    /// One for every campaign's folder.
    pub campaign: Option<PathBuf>,
}

/// What was last launched from a lobby the player hosted, single-player
/// and multiplayer apart, and the team setup last used while hosting.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct LobbiesKept {
    pub single_player: Option<LaunchKept>,
    pub multiplayer: Option<LaunchKept>,
    pub teams: Option<String>,
}

/// What a match was launched on.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct LaunchKept {
    /// The map's archive path, or a random map's name.
    pub map: String,
    pub random: Option<LaunchedRandom>,
    /// Each world rule's value, by id.
    pub rules: std::collections::BTreeMap<String, String>,
    /// The team setup, as games advertise it.
    pub teams: String,
}

/// The random map a match was launched on, as settled.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub struct LaunchedRandom {
    pub setup: String,
    pub size: [f64; 2],
    pub terrain: Vec<f64>,
    pub groups: std::collections::BTreeMap<String, f64>,
}

/// The Random Map dialog's settings for each type, by its setup's id, as
/// last confirmed.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct RandomMaps {
    pub setups: std::collections::BTreeMap<String, RandomMapKept>,
}

/// One type's settings, as confirming the dialog settled them.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub struct RandomMapKept {
    pub size: [f64; 2],
    /// Each terrain entry's value, in the setup's order.
    pub terrain: Vec<f64>,
    /// Each group's value, by the group as the setup writes it.
    pub groups: std::collections::BTreeMap<String, f64>,
}

/// The LAN screen's create and Join Direct boxes, as last used.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Lan {
    /// Empty for the default name, which follows the nickname.
    pub game_name: Option<String>,
    pub password: Option<String>,
    pub most_players: Option<usize>,
    pub observers: Option<bool>,
    pub join_address: Option<String>,
    pub join_port: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Levels {
    pub main: Option<f64>,
    pub fx: Option<f64>,
    pub speech: Option<f64>,
    pub music: Option<f64>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Switches {
    pub chat: Option<bool>,
    pub replies: Option<bool>,
}

/// Whether nothing in a table is set, which leaves it out of the file.
fn unset<T: Default + PartialEq>(table: &T) -> bool {
    *table == T::default()
}

impl Levels {
    fn get(&self, channel: Channel) -> Option<f64> {
        match channel {
            Channel::Main => self.main,
            Channel::Fx => self.fx,
            Channel::Speech => self.speech,
            Channel::Music => self.music,
        }
    }
}

/// The options file, and what it holds.
#[derive(Resource, Debug)]
pub struct Saved {
    /// Where it's written; none where it couldn't be read, so as not to
    /// write over what the player may want to mend.
    path: Option<PathBuf>,
    pub chosen: Chosen,
    /// Changed since last written.
    dirty: bool,
    /// When last changed, in real seconds.
    changed_at: f64,
}

impl Saved {
    /// What's at `path`, nothing chosen if there's no file there yet.
    pub fn read(path: PathBuf) -> Saved {
        let read = match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Chosen::default()),
            Err(e) => Err(e.to_string()),
        };
        match read {
            Ok(chosen) => Saved {
                path: Some(path),
                chosen,
                dirty: false,
                changed_at: 0.0,
            },
            Err(e) => {
                warn!("{}: {e}; the options chosen won't be kept", path.display());
                Saved::none()
            }
        }
    }

    /// Nothing chosen, and nowhere to keep what is.
    pub fn none() -> Saved {
        Saved {
            path: None,
            chosen: Chosen::default(),
            dirty: false,
            changed_at: 0.0,
        }
    }

    /// The nickname kept, if it still makes a name.
    pub fn nickname(&self) -> Option<String> {
        self.chosen.nickname.as_deref().and_then(tghost::name)
    }

    /// The interface's scale kept, if it's one it may be.
    pub fn ui_scale(&self) -> Option<f32> {
        self.chosen.ui_scale.filter(|s| UI_SCALES.contains(s))
    }

    /// Sizes and places `window` as kept, windowed until [`restore`] has
    /// it take the screen it's on, as it isn't on any yet.
    pub fn shape(&self, window: &mut Window) {
        if let Some([x, y]) = self.resolution() {
            window.resolution.set(x as f32, y as f32);
        }
        if let Some([x, y]) = self.chosen.position {
            window.position = WindowPosition::At(IVec2::new(x, y));
        }
    }

    pub fn resolution(&self) -> Option<[u32; 2]> {
        self.chosen.resolution.filter(|r| r.iter().all(|&n| n > 0))
    }

    /// Has the app's options start as kept, where the command line didn't
    /// already choose them.
    pub fn apply(&self, world: &mut World) {
        let chosen = &self.chosen;
        if let Some(id) = &chosen.hotkeys {
            world.resource_mut::<Options>().choose_hotkeys(id);
        }
        if let Some(on) = chosen.supply_border {
            world.insert_resource(Border(on));
        }
        if let Some(on) = chosen.elapsed_game_time {
            world.insert_resource(Elapsed(on));
        }
        if let Some(on) = chosen.object_names {
            world.insert_resource(ObjectNames(on));
        }
        if let Some(on) = chosen.damage_numbers {
            world.insert_resource(DamageNumbers(on));
        }
        if let Some(on) = chosen.camera_rotation {
            world.insert_resource(CameraRotation(on));
        }
        if let Some(speed) = chosen.camera_scroll_speed.filter(|s| s.is_finite()) {
            let [lo, hi] = tgdata::CameraScroll::TOPS;
            world.insert_resource(ScrollSpeed(speed.clamp(lo, hi)));
        }
        if let Some(zoom) = chosen.camera_zoom.filter(|z| z.is_finite()) {
            world.insert_resource(CameraZoom(zoom));
        }
        if let Some(on) = chosen.tooltips {
            world.insert_resource(Tooltips(on));
        }
        if let Some(on) = chosen.confirmation_dialogs {
            world.insert_resource(Confirming(on));
        }
        if let Some(aa) = chosen.anti_aliasing {
            world.insert_resource(aa);
        }
        chosen.log(&mut world.resource_mut::<LogSettings>());
        if let Some(hud) = chosen.hud {
            world.insert_resource(hud);
        }
        if chosen.subtitles.is_some() {
            world.insert_resource(Subtitles(chosen.subtitles));
        }
        let mut volumes = world.resource_mut::<Volumes>();
        for channel in Channel::ALL {
            if let Some(level) = chosen.volume.get(channel) {
                volumes.set(channel, level as f32);
            }
        }
        let mut sounds = world.resource_mut::<Sounds>();
        if let Some(on) = chosen.sounds.chat {
            sounds.switches.chat = on;
        }
        if let Some(on) = chosen.sounds.replies {
            sounds.switches.replies = on;
        }
        world.resource_mut::<Made>().take(&chosen.lan);
        (world.resource_mut::<crate::random_map::Remembered>()).take(&chosen.random_map);
        (world.resource_mut::<crate::last_launch::Launches>()).take(&chosen.lobby);
        (world.resource_mut::<crate::campaigns::Remembered>()).take(&chosen.campaigns);
        world.insert_resource(crate::saves::LastUsed(chosen.last_saves.clone()));
    }

    /// Keeps what's in `now` that differs from `before`. What's unset in
    /// `now`, as the window is once it's closed, unsets nothing. Whether
    /// anything kept changed.
    fn note(&mut self, before: &Chosen, now: &Chosen) -> bool {
        // A launch is kept whole, as what one leaves out, e.g. a random
        // map, isn't left from the one before.
        let mut replaced = false;
        let (was, launched) = (&before.lobby, &now.lobby);
        let kept = &mut self.chosen.lobby;
        for (was, now, kept) in [
            (
                &was.single_player,
                &launched.single_player,
                &mut kept.single_player,
            ),
            (
                &was.multiplayer,
                &launched.multiplayer,
                &mut kept.multiplayer,
            ),
        ] {
            if now.is_some() && was != now && kept != now {
                kept.clone_from(now);
                replaced = true;
            }
        }
        let [mut kept, was, now] = [&self.chosen, before, now].map(table);
        if !merge(&mut kept, &was, &now) && !replaced {
            return false;
        }
        match toml::Value::Table(kept).try_into() {
            Ok(chosen) => {
                self.chosen = chosen;
                self.dirty = true;
                true
            }
            Err(e) => {
                warn!("options: {e}");
                false
            }
        }
    }

    fn write(&mut self) {
        self.dirty = false;
        let Some(path) = &self.path else {
            return;
        };
        if let Err(e) = write(path, &self.chosen) {
            warn!("{}: {e}", path.display());
        }
    }
}

/// The options as the file would hold them, so they're compared one by
/// one without naming each.
fn table(chosen: &Chosen) -> toml::Table {
    toml::Table::try_from(chosen).unwrap_or_default()
}

/// Sets in `kept` each value in `now` that differs from `was`, down through
/// its tables; whether any did.
fn merge(kept: &mut toml::Table, was: &toml::Table, now: &toml::Table) -> bool {
    let mut changed = false;
    for (key, value) in now {
        let before = was.get(key);
        if let toml::Value::Table(now) = value {
            let was = before.and_then(toml::Value::as_table);
            let kept = kept.entry(key).or_insert_with(|| toml::Table::new().into());
            if let toml::Value::Table(kept) = kept {
                changed |= merge(kept, was.unwrap_or(&toml::Table::new()), now);
            }
        } else if before != Some(value) && kept.get(key) != Some(value) {
            kept.insert(key.clone(), value.clone());
            changed = true;
        }
    }
    changed
}

fn write(path: &Path, chosen: &Chosen) -> Result<(), String> {
    let text = toml::to_string(chosen).map_err(|e| e.to_string())?;
    write_whole(path, &text)
}

/// Writes `text` to the file at `path`, whole or not at all should the game
/// stop partway.
pub(crate) fn write_whole(path: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut partial = path.as_os_str().to_owned();
    partial.push(".new");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, text).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, path).map_err(|e| {
        // Not left beside the files for whatever reads the folder next.
        let _ = std::fs::remove_file(&partial);
        e.to_string()
    })
}

/// Keeps the options the player changes in [`Saved`], writing them once
/// they've settled, as a slider dragged or a name typed changes them on
/// every frame, or as the game exits.
pub struct SavedPlugin;

impl Plugin for SavedPlugin {
    fn build(&self, app: &mut App) {
        // After the window's mode follows a resize, which the window being
        // made has, so as not to be taken for the platform leaving the mode.
        app.add_systems(
            PreUpdate,
            restore
                .after(crate::options::follow_window)
                .run_if(resource_exists::<Saved>),
        )
        .add_systems(Last, keep.run_if(resource_exists::<Saved>));
    }
}

/// Once the window is made, keeps it on a screen there still is, no bigger
/// than the options would offer for it, and then, once it's settled there,
/// has it take that screen as kept: a window still being sized as it's
/// made would be taken back out of it.
/// For a moment after, it's put back on the screen it was kept on if the
/// platform shows it elsewhere.
#[allow(clippy::too_many_arguments)]
fn restore(
    mut commands: Commands,
    saved: Res<Saved>,
    mut window: Query<(Entity, &mut Window, Ref<RawHandleWrapper>), With<PrimaryWindow>>,
    monitors: Query<(Entity, &Monitor, Has<PrimaryMonitor>)>,
    mut resized: MessageReader<WindowResized>,
    time: Res<Time<Real>>,
    mut taking: Local<Option<(Display, MonitorSelection)>>,
    mut holding: Local<Option<Holding>>,
    _winit: NonSendMarker,
) {
    let settling = resized.read().count() > 0;
    let Ok((entity, mut window, handle)) = window.single_mut() else {
        return;
    };
    // Checked at least once, as the frame after the window is made may
    // take longer than the hold lasts.
    if let Some(hold) = &*holding {
        WINIT_WINDOWS.with_borrow(|w| hold.keep(w.get_window(entity).map(|w| &**w)));
        if time.elapsed() > hold.until {
            *holding = None;
        }
    }
    if let Some((display, on)) = *taking
        && !settling
    {
        *taking = None;
        // To go back to on leaving the whole screen.
        commands.insert_resource(WindowedSize(Some(window.size())));
        window.mode = display.mode_on(on);
    }
    if !handle.is_added() {
        return;
    }
    let at = match window.position {
        WindowPosition::At(at) => Some(at),
        _ => None,
    };
    let on = |m: &Monitor| at.is_some_and(|at| within(screen_of(m), at));
    let primary = monitors.iter().find(|(_, _, p)| *p).map(|(_, m, _)| m);
    let monitor = monitors.iter().find(|(_, m, _)| on(m));
    if at.is_some() && monitor.is_none() && !monitors.is_empty() {
        window.position = WindowPosition::Centered(MonitorSelection::Primary);
    }
    if let Some((_, m, _)) = monitor
        && let Some(at) = at
    {
        *holding = Some(Holding {
            at,
            screen: screen_of(m),
            until: time.elapsed() + HOLDING,
        });
    }
    let screen = monitor.map_or(MonitorSelection::Primary, |(e, _, _)| {
        MonitorSelection::Entity(e)
    });
    let room = monitor.map(|(_, m, _)| m).or(primary).map(room);
    if room.is_some_and(|room| !size_of(&window).cmplt(room).all())
        && let Some(fits) = fitting(room).last()
    {
        window.resolution.set(fits.x as f32, fits.y as f32);
    }
    let display = match saved.chosen.display {
        Some(Display::Fullscreen) if on_wayland(&handle) => Some(Display::Borderless),
        Some(Display::Windowed) | None => None,
        d => d,
    };
    *taking = display.map(|d| (d, screen));
}

/// How long after the window is made it's put back where it was kept
/// whenever it's found on another screen: macOS may show a new window on
/// the main screen whatever position it's made at, without saying it's
/// moved it.
const HOLDING: std::time::Duration = std::time::Duration::from_secs(2);

/// Where the window was kept, and the screen that's on, while [`HOLDING`].
struct Holding {
    at: IVec2,
    screen: IRect,
    until: std::time::Duration,
}

impl Holding {
    /// Puts `window` back where it was kept if it's left that screen.
    fn keep(&self, window: Option<&winit::window::Window>) {
        let Some(window) = window else {
            return;
        };
        let Ok(now) = window.outer_position() else {
            return;
        };
        if !within(self.screen, IVec2::new(now.x, now.y)) {
            window.set_outer_position(winit::dpi::PhysicalPosition::new(self.at.x, self.at.y));
        }
    }
}

/// Whether `at` is on `screen`, whose far edges are the next screen's.
fn within(screen: IRect, at: IVec2) -> bool {
    at.cmpge(screen.min).all() && at.cmplt(screen.max).all()
}

/// The part of the desktop `monitor` shows, in physical pixels.
fn screen_of(monitor: &Monitor) -> IRect {
    let size = IVec2::new(
        monitor.physical_width as i32,
        monitor.physical_height as i32,
    );
    IRect::from_corners(monitor.physical_position, monitor.physical_position + size)
}

/// A volume as kept, to the nearest percent, which writes as it reads.
fn percent(level: f32) -> f64 {
    (f64::from(level) * 100.0).round() / 100.0
}

/// Seconds after the last change that the options are written.
const SETTLED: f64 = 1.0;

/// The options as they are now.
#[derive(bevy::ecs::system::SystemParam)]
struct Now<'w, 's> {
    nickname: Res<'w, Nickname>,
    nickname_set: Res<'w, NicknameSet>,
    options: Res<'w, Options>,
    border: Res<'w, Border>,
    elapsed: Res<'w, Elapsed>,
    names: Res<'w, ObjectNames>,
    damage: Res<'w, DamageNumbers>,
    rotation: Res<'w, CameraRotation>,
    scroll_speed: Res<'w, ScrollSpeed>,
    zoom: Res<'w, CameraZoom>,
    tooltips: Res<'w, Tooltips>,
    confirming: Res<'w, Confirming>,
    anti_aliasing: Res<'w, AntiAliasing>,
    ui_scale: Res<'w, UiScaleSetting>,
    hud: Res<'w, Hud>,
    log: Res<'w, LogSettings>,
    subtitles: Res<'w, Subtitles>,
    volumes: Res<'w, Volumes>,
    sounds: Res<'w, Sounds>,
    made: Res<'w, Made>,
    random_maps: Res<'w, crate::random_map::Remembered>,
    launches: Res<'w, crate::last_launch::Launches>,
    campaigns: Res<'w, crate::campaigns::Remembered>,
    last_saves: Res<'w, crate::saves::LastUsed>,
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    /// What [`Now::shown`] last was.
    shown: Local<'s, Option<Shown>>,
}

/// What of the window the options keep, which changes far less often than
/// the window does, e.g. as the cursor moves over it.
type Shown = (Option<Display>, Option<[u32; 2]>, Option<[i32; 2]>);

impl Now<'_, '_> {
    /// Whether any of the options may have changed since last looked at.
    fn changed(&mut self) -> bool {
        let shown = Some(self.shown());
        let moved = *self.shown != shown;
        *self.shown = shown;
        moved
            || self.nickname.is_changed()
            || self.nickname_set.is_changed()
            || self.options.is_changed()
            || self.border.is_changed()
            || self.elapsed.is_changed()
            || self.names.is_changed()
            || self.damage.is_changed()
            || self.rotation.is_changed()
            || self.scroll_speed.is_changed()
            || self.zoom.is_changed()
            || self.tooltips.is_changed()
            || self.confirming.is_changed()
            || self.anti_aliasing.is_changed()
            || self.ui_scale.is_changed()
            || self.hud.is_changed()
            || self.log.is_changed()
            || self.subtitles.is_changed()
            || self.volumes.is_changed()
            || self.sounds.is_changed()
            || self.made.is_changed()
            || self.random_maps.is_changed()
            || self.launches.is_changed()
            || self.campaigns.is_changed()
            || self.last_saves.is_changed()
    }

    fn shown(&self) -> Shown {
        let window = self.window.single().ok();
        let display = window.map(|w| Display::of(w.mode));
        // Taking the whole screen sizes the window to it.
        let resolution = window
            .filter(|_| display == Some(Display::Windowed))
            .map(|w| size_of(w).to_array());
        let position = window.and_then(|w| match w.position {
            WindowPosition::At(at) => Some(at.to_array()),
            _ => None,
        });
        (display, resolution, position)
    }

    fn chosen(&self) -> Chosen {
        let (display, resolution, position) = self.shown();
        let volumes = *self.volumes;
        let level = |c| Some(percent(volumes.get(c)));
        Chosen {
            // Left unsaid until it's set, so the player is asked for one.
            nickname: self.nickname_set.0.then(|| self.nickname.0.clone()),
            hotkeys: self.options.hotkeys().map(|c| c.id.as_str().to_string()),
            supply_border: Some(self.border.0),
            elapsed_game_time: Some(self.elapsed.0),
            object_names: Some(self.names.0),
            damage_numbers: Some(self.damage.0),
            camera_rotation: Some(self.rotation.0),
            camera_scroll_speed: Some(self.scroll_speed.0),
            camera_zoom: Some(self.zoom.0),
            tooltips: Some(self.tooltips.0),
            confirmation_dialogs: Some(self.confirming.0),
            display,
            resolution,
            position,
            anti_aliasing: Some(*self.anti_aliasing),
            ui_scale: Some(self.ui_scale.0),
            hud: Some(*self.hud),
            subtitles: self.subtitles.0,
            message_log: LogKept {
                lines: Some(self.log.lines),
                fade_ms: Some(self.log.fade_ms.round() as u32),
            },
            notifications: self.log.switched.clone(),
            volume: Levels {
                main: level(Channel::Main),
                fx: level(Channel::Fx),
                speech: level(Channel::Speech),
                music: level(Channel::Music),
            },
            sounds: Switches {
                chat: Some(self.sounds.switches.chat),
                replies: Some(self.sounds.switches.replies),
            },
            lan: self.made.kept(),
            random_map: self.random_maps.kept(),
            lobby: self.launches.kept(),
            campaigns: self.campaigns.kept(),
            last_saves: self.last_saves.0.clone(),
        }
    }
}

fn keep(
    mut now: Now,
    mut saved: ResMut<Saved>,
    mut before: Local<Option<Chosen>>,
    pages: Query<(), With<Page>>,
    time: Res<Time<Real>>,
    mut exits: MessageReader<AppExit>,
) {
    let at = time.elapsed_secs_f64();
    if before.is_none() || now.changed() {
        let chosen = now.chosen();
        // As the game started, which isn't the player's choice.
        if let Some(was) = before.as_ref() {
            let mut was = was.clone();
            // The window's mode and size are chosen in the options; out of
            // them, it's the platform that changes them, e.g. to fit a size
            // too big for the screen.
            if pages.is_empty() {
                was.display = chosen.display;
                was.resolution = chosen.resolution;
            }
            if saved.note(&was, &chosen) {
                saved.changed_at = at;
            }
        }
        *before = Some(chosen);
    }
    let exiting = exits.read().count() > 0;
    if saved.dirty && (exiting || at - saved.changed_at >= SETTLED) {
        saved.write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_on_the_seam_is_on_the_next_screen() {
        let main = IRect::new(0, 0, 6400, 3600);
        let beside = IRect::new(6400, 0, 10512, 2658);
        let seam = IVec2::new(6400, 100);
        assert!(!within(main, seam));
        assert!(within(beside, seam));
        assert!(within(beside, IVec2::new(7748, 342)));
        assert!(!within(beside, IVec2::new(7748, 2658)));
    }

    #[test]
    fn a_scratch_folder_keeps_what_is_written_there_until_the_run_ends() {
        let scratch = Scratch::new("tgclient-test");
        let options = scratch.options();
        let save = options.with_file_name("Save").join("mine.RSG");
        write_whole(&save, b"saved").unwrap();
        assert!(save.exists());
        drop(scratch);
        assert!(!options.parent().unwrap().exists());
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tgclient-saved-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        dir.join("sub").join(FILE)
    }

    #[test]
    fn what_is_written_is_read_back() {
        let path = temp("round-trip");
        let mut saved = Saved::read(path.clone());
        assert_eq!(saved.chosen, Chosen::default());
        saved.chosen = Chosen {
            nickname: Some("bob".into()),
            hotkeys: Some("visual".into()),
            display: Some(Display::Borderless),
            resolution: Some([1600, 900]),
            anti_aliasing: Some(AntiAliasing::Smaa),
            ui_scale: Some(1.25),
            hud: Some(Hud::Original),
            subtitles: Some(false),
            object_names: Some(false),
            volume: Levels {
                music: Some(0.25),
                ..default()
            },
            message_log: LogKept {
                lines: Some(8),
                fade_ms: Some(2500),
            },
            notifications: BTreeMap::from([("UIEventFilterEngagement".into(), true)]),
            ..default()
        };
        saved.write();
        assert_eq!(Saved::read(path).chosen, saved.chosen);
    }

    #[test]
    fn a_file_that_cant_be_read_is_not_written_over() {
        let path = temp("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "display = \"sideways\"").unwrap();
        let mut saved = Saved::read(path.clone());
        assert_eq!(saved.chosen, Chosen::default());
        saved.chosen.ui_scale = Some(2.0);
        saved.write();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "display = \"sideways\""
        );
    }

    #[test]
    fn only_what_changes_is_kept() {
        let mut saved = Saved::none();
        saved.chosen.ui_scale = Some(1.5);
        let start = Chosen {
            nickname: Some("Player".into()),
            ui_scale: Some(0.75),
            display: Some(Display::Windowed),
            ..default()
        };
        // A scale started with, unchanged, leaves the kept one.
        saved.note(&start, &start);
        assert!(!saved.dirty);
        assert_eq!(saved.chosen.ui_scale, Some(1.5));
        let renamed = Chosen {
            nickname: Some("bob".into()),
            ..start.clone()
        };
        saved.note(&start, &renamed);
        assert!(saved.dirty);
        assert_eq!(saved.chosen.nickname.as_deref(), Some("bob"));
        assert_eq!(saved.chosen.ui_scale, Some(1.5));
        // No window, as the game closes, unsets nothing.
        let closed = Chosen {
            display: None,
            ..renamed.clone()
        };
        saved.note(&renamed, &closed);
        assert_eq!(saved.chosen.display, None);
        saved.chosen.display = Some(Display::Fullscreen);
        saved.note(&renamed, &closed);
        assert_eq!(saved.chosen.display, Some(Display::Fullscreen));
    }

    #[test]
    fn a_volume_changed_is_kept_alone_of_its_table() {
        let mut saved = Saved::none();
        saved.chosen.volume.fx = Some(0.5);
        let level = |music| Chosen {
            volume: Levels {
                main: Some(0.8),
                music: Some(music),
                ..default()
            },
            ..default()
        };
        assert!(saved.note(&level(0.7), &level(0.25)));
        let kept = &saved.chosen.volume;
        assert_eq!(
            (kept.main, kept.fx, kept.music),
            (None, Some(0.5), Some(0.25))
        );
        assert!(!saved.note(&level(0.25), &level(0.25)));
    }

    #[test]
    fn a_launch_is_kept_whole() {
        let mut saved = Saved::none();
        let random = LaunchKept {
            map: "France".into(),
            random: Some(LaunchedRandom {
                setup: "rmc_france".into(),
                ..default()
            }),
            teams: "4v4".into(),
            ..default()
        };
        saved.chosen.lobby.single_player = Some(random.clone());
        let launched = |launch: LaunchKept| Chosen {
            lobby: LobbiesKept {
                single_player: Some(launch),
                ..default()
            },
            ..default()
        };
        let scenario = LaunchKept {
            map: "Maps/(2v2)Berlin.map".into(),
            teams: "2v2".into(),
            ..default()
        };
        assert!(saved.note(&launched(random), &launched(scenario.clone())));
        assert_eq!(saved.chosen.lobby.single_player, Some(scenario));
    }

    #[test]
    fn a_volume_is_written_as_it_reads() {
        let mut chosen = Chosen::default();
        chosen.volume.music = Some(percent(0.73));
        chosen.volume.fx = Some(percent(0.7349));
        let text = toml::to_string(&chosen).unwrap();
        assert!(text.contains("music = 0.73\n"), "{text}");
        assert!(text.contains("fx = 0.73\n"), "{text}");
    }

    #[test]
    fn the_log_takes_what_is_kept_of_it_as_far_as_the_options_allow() {
        let mut log = LogSettings {
            lines: 5,
            fade_ms: 10000.0,
            switched: BTreeMap::from([
                ("UIEventFilterEngagement".into(), false),
                ("UIEventFilterProduction".into(), true),
            ]),
        };
        let chosen = Chosen {
            message_log: LogKept {
                lines: Some(40),
                fade_ms: Some(2500),
            },
            notifications: BTreeMap::from([
                ("UIEventFilterEngagement".into(), true),
                ("UIEventFilterSiege".into(), false),
            ]),
            ..default()
        };
        chosen.log(&mut log);
        assert_eq!((log.lines, log.fade_ms), (15, 2500.0));
        let switched: Vec<_> = log.switched.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        assert_eq!(
            switched,
            [
                ("UIEventFilterEngagement", true),
                ("UIEventFilterProduction", true),
            ],
            "one the game has no switch for is passed over"
        );
    }

    #[test]
    fn kept_choices_that_no_longer_make_sense_are_passed_over() {
        let mut saved = Saved::none();
        saved.chosen.nickname = Some("   ".into());
        saved.chosen.ui_scale = Some(9.0);
        assert_eq!(saved.nickname(), None);
        assert_eq!(saved.ui_scale(), None);
    }
}
