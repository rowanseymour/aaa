//! What the options set of the log: how many lines it shows, how long each
//! stays up, and which game events the player is told of.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use bevy::prelude::*;
use tgdata::InterfaceVars;

use super::MessageLog;
use super::{SHOWN, UP_MS};

const LINES_SETTING: &str = "UIMessageLogMaximumLines";
const FADE_SETTING: &str = "UIMessageLogFadeTime";
/// How many lines the options let show at once, and how many milliseconds
/// they let each stay up.
pub const LINES: RangeInclusive<usize> = 1..=15;
pub const FADE_MS: RangeInclusive<f32> = 1.0..=20000.0;

/// A switch the options offer for which game events the player is told of.
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    /// What the options call it.
    pub label: String,
    /// The setting it switches.
    pub setting: String,
    /// Whether it's on while its setting is false.
    pub inverted: bool,
    /// Which of the others, by position, has to be on for it to matter.
    pub under: Option<usize>,
}

impl Notification {
    /// The switches the options dialog's data names, as
    /// [`tgdata::GameData::notification_switches`] gives them: each switches
    /// the setting its name says, except that an "audio only" one keeps the
    /// lines of what it's under from showing, leaving their sounds.
    pub fn all(named: Vec<(String, Option<String>)>) -> Vec<Notification> {
        let setting = |name: &str| {
            let name = name.strip_prefix("Toggle").unwrap_or(name);
            format!("UI{name}")
        };
        let names: Vec<_> = named.iter().map(|(n, _)| n.clone()).collect();
        (named.into_iter())
            .map(|(name, label)| {
                let label = label.unwrap_or_else(|| name.clone());
                match name.strip_suffix("AudioOnly") {
                    Some(of) => Notification {
                        label,
                        setting: format!("{}Messages", setting(of)),
                        inverted: true,
                        under: names.iter().position(|n| n == of),
                    },
                    None => Notification {
                        label,
                        setting: setting(&name),
                        inverted: false,
                        under: None,
                    },
                }
            })
            .collect()
    }
}

/// The log's settings as the options have them.
#[derive(Resource, Clone, PartialEq, Debug)]
pub struct LogSettings {
    /// How many lines show at once.
    pub lines: usize,
    /// How long each stays up before it fades, in milliseconds.
    pub fade_ms: f32,
    /// What each notification switch's setting is, by its name.
    pub switched: BTreeMap<String, bool>,
}

impl Default for LogSettings {
    /// As stock, with no switches.
    fn default() -> Self {
        LogSettings::of(&InterfaceVars::default(), &[])
    }
}

impl LogSettings {
    /// As `vars` set them, for `switches`.
    pub fn of(vars: &InterfaceVars, switches: &[Notification]) -> LogSettings {
        LogSettings {
            lines: vars.get(LINES_SETTING).unwrap_or(SHOWN),
            fade_ms: vars.get(FADE_SETTING).unwrap_or(UP_MS),
            // As the log takes those the files don't set.
            switched: (switches.iter())
                .map(|s| (s.setting.clone(), vars.flag(&s.setting, false)))
                .collect(),
        }
        .clamped()
    }

    /// Held to what the options allow.
    pub fn clamped(mut self) -> LogSettings {
        self.lines = self.lines.clamp(*LINES.start(), *LINES.end());
        self.fade_ms = self.fade_ms.clamp(*FADE_MS.start(), *FADE_MS.end());
        self
    }

    /// Whether `switch` is on.
    pub fn on(&self, switch: &Notification) -> bool {
        self.switched.get(&switch.setting).copied().unwrap_or(false) != switch.inverted
    }

    /// Turns `switch` on or off.
    pub fn flip(&mut self, switch: &Notification) {
        let set = self.switched.entry(switch.setting.clone()).or_default();
        *set = !*set;
    }

    pub(super) fn apply(&self, log: &mut MessageLog) {
        let vars = &mut log.look.vars;
        vars.set(LINES_SETTING, self.lines);
        vars.set(FADE_SETTING, self.fade_ms);
        for (setting, on) in &self.switched {
            vars.set(setting, on);
        }
        log.keep_to_vars();
    }
}

/// Has the log keep to the settings, from when it starts and as they
/// change.
pub fn keep_to(settings: Res<LogSettings>, log: Option<ResMut<MessageLog>>) {
    if let Some(mut log) = log.filter(|l| settings.is_changed() || l.is_added()) {
        settings.apply(&mut log);
    }
}
