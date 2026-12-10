//! What a lobby the player hosts starts on: what was last launched from
//! one of their own, single-player and multiplayer apart, else the data's
//! default random map.

use bevy::prelude::*;
use tgdata::{Id, RuleValues};
use tgmap::{Brief, Player, RandomMap, Sliders};

use crate::Data;
use crate::lobby::Lobby;
use crate::presets::Preset;
use crate::saved::{LaunchKept, LaunchedRandom, LobbiesKept};

/// What was last launched from a lobby the player hosted, for single-player
/// and multiplayer, and the team setup last used while hosting.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub(crate) struct Launches {
    single: Option<Launch>,
    multi: Option<Launch>,
    /// As games advertise it, e.g. `4v4`.
    teams: Option<String>,
}

/// What a match was launched on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Launch {
    /// The map's archive path, or a random map's name.
    pub(crate) map: String,
    pub(crate) random: Option<RandomMap>,
    pub(crate) rules: RuleValues,
    /// The team setup, as games advertise it.
    pub(crate) teams: String,
}

/// What a hosted lobby starts on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Start {
    pub(crate) map: String,
    pub(crate) random: Option<RandomMap>,
    pub(crate) rules: RuleValues,
    pub(crate) preset: Preset,
}

impl Launches {
    fn of(&self, multiplayer: bool) -> Option<&Launch> {
        match multiplayer {
            true => self.multi.as_ref(),
            false => self.single.as_ref(),
        }
    }

    /// Keeps what `lobby` launches with.
    pub(crate) fn launched(&mut self, lobby: &Lobby, multiplayer: bool) {
        // Only maps are started on again.
        if lobby.saved().is_some() {
            return;
        }
        let teams = lobby.written_teams();
        let launch = Launch {
            map: lobby.map().to_string(),
            random: lobby.random().cloned(),
            rules: lobby.rules().clone(),
            teams: teams.clone().unwrap_or_default(),
        };
        match multiplayer {
            true => self.multi = Some(launch),
            false => self.single = Some(launch),
        }
        self.teams = teams.or(self.teams.take());
    }

    /// Keeps the team setup `lobby` is on, as the player hosting it chose.
    pub(crate) fn chose_teams(&mut self, lobby: &Lobby) {
        if let Some(teams) = lobby.written_teams() {
            self.teams = Some(teams);
        }
    }

    /// What a lobby the player hosts starts on, in a `multiplayer` game or
    /// not; none where there's nothing to play.
    pub(crate) fn start(&self, data: &Data, multiplayer: bool) -> Option<Start> {
        let last = self.of(multiplayer);
        let kept = last.filter(|l| still_there(data, l)).map(|l| Start {
            map: l.map.clone(),
            random: l.random.clone(),
            rules: l.rules.clone(),
            preset: Preset::Custom,
        });
        let default = data.0.lobby_random_map(multiplayer);
        let (mut start, defaulted) = match kept {
            Some(start) => (start, false),
            None => (default_random(data, &default)?, true),
        };
        let brief = crate::lobby::brief(&data.0, &start.map, start.random.as_ref()).ok()?;
        let fits = |w: &str| Preset::from_written(w, &brief.players, brief.teams.len());
        let remembered = [last.map(|l| l.teams.as_str()), self.teams.as_deref()];
        let preset = (remembered.into_iter().flatten()).find_map(fits);
        start.preset = preset.unwrap_or_else(|| {
            let most = data.0.team_setups_listed();
            Preset::fallback(&brief.players, brief.teams.len(), most)
        });
        if defaulted && let Some(preset) = fits(&default.teams) {
            start.preset = preset;
        }
        Some(start)
    }

    /// As the options keep it.
    pub(crate) fn kept(&self) -> LobbiesKept {
        // Written as they read, which reads back as the same value.
        let wide = |v: f32| v.to_string().parse().unwrap_or(f64::from(v));
        let kept = |l: &Launch| LaunchKept {
            map: l.map.clone(),
            random: l.random.as_ref().map(|r| LaunchedRandom {
                setup: r.setup.to_string(),
                size: r.size.map(wide),
                terrain: r.terrain.iter().map(|&v| wide(v)).collect(),
                groups: (r.groups.iter())
                    .map(|(g, &v)| (g.to_string(), wide(v)))
                    .collect(),
            }),
            rules: (l.rules.iter())
                .map(|(id, v)| (id.to_string(), v.clone()))
                .collect(),
            teams: l.teams.clone(),
        };
        LobbiesKept {
            single_player: self.single.as_ref().map(kept),
            multiplayer: self.multi.as_ref().map(kept),
            teams: self.teams.clone(),
        }
    }

    /// Starts as `kept` has it.
    pub(crate) fn take(&mut self, kept: &LobbiesKept) {
        let taken = |k: &LaunchKept| Launch {
            map: k.map.clone(),
            random: k.random.as_ref().map(|r| RandomMap {
                setup: Id::from(r.setup.as_str()),
                size: r.size.map(|v| v as f32),
                terrain: r.terrain.iter().map(|&v| v as f32).collect(),
                groups: (r.groups.iter())
                    .map(|(g, &v)| (Id::from(g.as_str()), v as f32))
                    .collect(),
            }),
            rules: (k.rules.iter())
                .map(|(id, v)| (Id::from(id.as_str()), v.clone()))
                .collect(),
            teams: k.teams.clone(),
        };
        self.single = kept.single_player.as_ref().map(taken);
        self.multi = kept.multiplayer.as_ref().map(taken);
        self.teams.clone_from(&kept.teams);
    }
}

/// Whether what `launch` played can be played again as it was: its map
/// still there, or its random map type with the same values.
fn still_there(data: &Data, launch: &Launch) -> bool {
    match &launch.random {
        Some(random) => (data.0.random_map_setups().iter())
            .find(|s| s.id == random.setup)
            .is_some_and(|s| random.sliders().fit(s)),
        None => crate::lobby::has_map(data, &launch.map, None),
    }
}

/// The data's default random map: its type, else the first listed, every
/// value in the middle of its range, at its size if the type offers it,
/// under the type's world rules.
fn default_random(data: &Data, default: &tgdata::LobbyRandomMap) -> Option<Start> {
    let setups = data.0.random_map_setups();
    let named = default.setup.as_ref();
    let setup = (named.and_then(|id| setups.iter().find(|s| s.id == *id)))
        .or_else(|| setups.iter().find(|s| s.listed))?;
    let mut sliders = Sliders::middle(setup);
    if (setup.sizes.iter()).any(|z| [z.width, z.height] == default.size) {
        sliders.size = default.size;
    }
    let mut numbers = crate::random::Random::of_launch();
    let random = RandomMap::settle(setup, &sliders, || numbers.next());
    let rules = Brief::random(&data.0, &setup.id).ok()?.rules.values;
    Some(Start {
        map: setup.name.clone(),
        random: Some(random),
        rules,
        preset: Preset::Custom,
    })
}

/// The computer players a single-player lobby hands its open sides, in
/// side order: those it had, in the order they had sides, then new ones
/// playing by a profile at random; the rest are let go.
pub(crate) fn hand_out(had: Vec<Option<Id>>, open: &[u32]) -> Vec<(u32, Option<Id>)> {
    let profiles = had.into_iter().chain(std::iter::repeat(None));
    open.iter().copied().zip(profiles).collect()
}

/// The sides of `players` in side order, of those `playing`.
pub(crate) fn in_side_order(players: &[Player], playing: &[u32]) -> Vec<u32> {
    (tgmap::sides(players))
        .map(|p| p.id)
        .filter(|p| playing.contains(p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sides_get_the_computer_players_there_were_then_new_ones() {
        let had = vec![
            Some(Id::from("konev_sai")),
            None,
            Some(Id::from("zhukov_sai")),
        ];
        // Fewer sides: the last is let go.
        assert_eq!(
            hand_out(had.clone(), &[3, 5]),
            [(3, Some(Id::from("konev_sai"))), (5, None)]
        );
        // More: new ones at random.
        assert_eq!(hand_out(had, &[1, 2, 3, 4]).last(), Some(&(4, None)));
    }

    #[test]
    fn launches_are_kept_and_taken_back() {
        let launch = Launch {
            map: "France".into(),
            random: Some(RandomMap {
                setup: Id::from("rmc_france"),
                size: [384.0, 512.0],
                terrain: vec![1.5, 0.25],
                groups: [(Id::from("trees"), 4.0001)].into(),
            }),
            rules: [(Id::from("FogOfWar"), "true".to_string())].into(),
            teams: "4v4".into(),
        };
        let launches = Launches {
            single: Some(launch.clone()),
            multi: Some(Launch {
                map: "Maps/(2v2)Berlin.map".into(),
                random: None,
                ..launch
            }),
            teams: Some("2v2".into()),
        };
        let text = toml::to_string(&launches.kept()).unwrap();
        assert!(text.contains("trees = 4.0001"), "{text}");
        let mut taken = Launches::default();
        taken.take(&toml::from_str(&text).unwrap());
        assert_eq!(taken, launches);
    }
}
