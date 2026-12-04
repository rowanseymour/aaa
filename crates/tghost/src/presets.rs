//! The ways a lobby can arrange a map's sides into teams: as the map has
//! them, or a team setup as games advertise it, so many sides on each of
//! the map's teams in order and so many on none.

use serde::{Deserialize, Serialize};
use tgmap::Player;

/// The most sides a match has.
const MOST: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Sent")]
pub enum Preset {
    #[default]
    /// The teams the map was made with, every side playing.
    Custom,
    /// So many sides on each of the map's teams, in its order, and so many
    /// on no team. No trailing team is empty.
    Setup { teams: Vec<usize>, alone: usize },
}

/// A [`Preset`] as it comes from another machine, taken only where it
/// could be one a lobby lists, so that a host can't have a guest arrange
/// more sides than any map has.
#[derive(Deserialize)]
enum Sent {
    Custom,
    Setup { teams: Vec<usize>, alone: usize },
}

impl TryFrom<Sent> for Preset {
    type Error = &'static str;

    fn try_from(sent: Sent) -> Result<Preset, &'static str> {
        match sent {
            Sent::Custom => Ok(Preset::Custom),
            Sent::Setup { teams, alone } => {
                let sides = teams.iter().try_fold(alone, |n, &t| n.checked_add(t));
                let fits = teams.len() <= MOST && sides.is_some_and(|n| (2..=MOST).contains(&n));
                match fits && teams.last() != Some(&0) {
                    true => Ok(Preset::Setup { teams, alone }),
                    false => Err("no such team setup"),
                }
            }
        }
    }
}

/// What a lobby calls the setups it can't write as counts.
#[derive(Debug, Clone)]
pub struct Labels {
    /// The map's own teams.
    pub custom: String,
    /// No teams, with `%d` for how many sides.
    pub free_for_all: String,
}

impl Default for Labels {
    fn default() -> Self {
        Labels {
            custom: "Custom".into(),
            free_for_all: "%d Free For All".into(),
        }
    }
}

impl Preset {
    /// The setup with `teams` on the map's teams in order, after which
    /// `alone` sides play on none.
    pub fn setup(mut teams: Vec<usize>, alone: usize) -> Preset {
        while teams.last() == Some(&0) {
            teams.pop();
        }
        Preset::Setup { teams, alone }
    }

    /// So many sides, each on its own.
    pub fn free_for_all(n: usize) -> Preset {
        Preset::setup(Vec::new(), n)
    }

    /// As the Teams dropdown shows it: e.g. `4v4`, `3v3v1v1` or `3 Free
    /// For All`.
    pub fn label(&self, labels: &Labels) -> String {
        match self {
            Preset::Custom => labels.custom.clone(),
            Preset::Setup { teams, alone } if teams.is_empty() => {
                labels.free_for_all.replace("%d", &alone.to_string())
            }
            Preset::Setup { teams, alone } => {
                let counts = teams.iter().filter(|&&n| n > 0);
                let counts = counts.chain(std::iter::repeat_n(&1, *alone));
                counts.map(usize::to_string).collect::<Vec<_>>().join("v")
            }
        }
    }

    /// How many of a map's `players` are on each team played as this, as
    /// Game Info gives the setup: as the map has them for
    /// [`Preset::Custom`], each side without a team alone.
    pub fn teams(&self, players: &[Player]) -> Vec<u32> {
        let teams = self.arrange(players).unwrap_or_else(|| {
            let loners = tgmap::sides(players).filter(|p| p.team.is_none());
            groups(players)
                .into_iter()
                .chain(loners.map(|p| vec![p.id]))
                .collect()
        });
        let teams = teams.iter().filter(|t| !t.is_empty());
        teams.map(|t| t.len() as u32).collect()
    }

    /// The sides it takes; none for [`Preset::Custom`], which takes them all.
    fn sides(&self) -> Option<usize> {
        match self {
            Preset::Custom => None,
            Preset::Setup { teams, alone } => Some(teams.iter().sum::<usize>() + alone),
        }
    }

    /// The setups the Teams dropdown lists for a map's `players`, with
    /// `teams` teams, at most `most` worked out: [`Preset::Custom`], then
    /// those worked out in order. A map with a side that's the computer's
    /// alone, as in a mission, is played only as made.
    pub fn offered(players: &[Player], teams: usize, most: usize) -> Vec<Preset> {
        let mut offered = vec![Preset::Custom];
        if tgmap::sides(players).any(|p| !p.playable) {
            return offered;
        }
        let held = Held::of(players, teams);
        let setups = ordered(&held, worked_out(&held), most);
        offered.extend(setups.iter().map(|w| held.preset(w)));
        offered
    }

    /// The setup a map is made for: its own teams if every side is on one
    /// and they're the same size, else [`Preset::Custom`].
    pub fn made_for(players: &[Player]) -> Preset {
        let groups = groups(players);
        let size = groups.first().map_or(0, Vec::len);
        let even = groups.iter().all(|g| g.len() == size);
        let teamed = tgmap::sides(players).all(|p| p.team.is_some());
        let teams = players
            .iter()
            .filter_map(|p| p.team)
            .max()
            .map_or(0, |t| t + 1);
        let counts = Held::of(players, teams).teams;
        match teamed && even && size > 0 {
            true => Preset::setup(counts, 0),
            false => Preset::Custom,
        }
    }

    /// The teams it puts the map's sides in, by player id: each of the
    /// map's teams it fills, from the team's own sides and then from those
    /// on none, then each side alone; `None` for [`Preset::Custom`], or
    /// where the map hasn't the sides.
    pub fn arrange(&self, players: &[Player]) -> Option<Vec<Vec<u32>>> {
        let Preset::Setup { teams, alone } = self else {
            return None;
        };
        let mut free = tgmap::sides(players)
            .filter(|p| p.team.is_none())
            .map(|p| p.id);
        let mut arranged = Vec::new();
        for (t, &n) in teams.iter().enumerate() {
            let own = tgmap::sides(players).filter(|p| p.team == Some(t));
            let mut team: Vec<u32> = own.map(|p| p.id).collect();
            if team.len() > n {
                return None;
            }
            while team.len() < n {
                team.push(free.next()?);
            }
            arranged.push(team);
        }
        for _ in 0..*alone {
            arranged.push(vec![free.next()?]);
        }
        Some(arranged)
    }

    /// The preset playing a map's `players`, with `teams` teams, as
    /// `written` has them, if it fits the map.
    pub fn from_written(written: &str, players: &[Player], teams: usize) -> Option<Preset> {
        let held = Held::of(players, teams);
        let written = read(written)?;
        held.fit(&written).then(|| held.preset(&written))
    }

    /// As games advertise it, for a map's `players` with `teams` teams.
    pub fn written(&self, players: &[Player], teams: usize) -> String {
        let held = Held::of(players, teams);
        let (counts, alone) = match self {
            Preset::Custom => (held.teams.clone(), held.free),
            Preset::Setup { teams, alone } => {
                let mut counts = teams.clone();
                counts.resize(counts.len().max(held.teams.len()), 0);
                (counts, *alone)
            }
        };
        let written = counts.into_iter().chain(std::iter::repeat_n(1, alone));
        written.map(|n| n.to_string()).collect::<Vec<_>>().join("v")
    }

    /// The preset a lobby falls back to for a map's `players`, with
    /// `teams` teams, as nothing remembered fits: among those
    /// [`Preset::offered`], the first worked out, or a later one taking
    /// more sides before any that takes fewer.
    pub fn fallback(players: &[Player], teams: usize, most: usize) -> Preset {
        let offered = Preset::offered(players, teams, most);
        let mut worked_out = offered.into_iter().filter_map(|p| Some((p.sides()?, p)));
        let Some(mut picked) = worked_out.next() else {
            return Preset::made_for(players);
        };
        for (sides, preset) in worked_out {
            if sides < picked.0 {
                break;
            }
            if sides > picked.0 {
                picked = (sides, preset);
            }
        }
        picked.1
    }
}

/// A team setup as games advertise it: a count for each of a map's teams
/// in order, then a 1 for each side to play on no team, e.g. `4v4` or
/// `0v0v0v0v1v1`.
type Written = Vec<usize>;

/// What of a map's sides a team setup is fitted to: how many of its sides
/// are on each of its teams, and how many are on none.
struct Held {
    teams: Vec<usize>,
    free: usize,
}

impl Held {
    fn of(players: &[Player], teams: usize) -> Held {
        let on = |t| tgmap::sides(players).filter(|p| p.team == Some(t)).count();
        Held {
            teams: (0..teams).map(on).collect(),
            free: tgmap::sides(players).filter(|p| p.team.is_none()).count(),
        }
    }

    /// Whether `written` fits: no team given fewer sides than it holds,
    /// nor more than the free sides make up, and only 0 or 1 where a side
    /// plays on no team.
    fn fit(&self, written: &[usize]) -> bool {
        let mut wanted = 0;
        for (i, &n) in written.iter().enumerate() {
            match self.teams.get(i) {
                Some(&held) if n < held => return false,
                Some(&held) => wanted += n - held,
                None if n > 1 => return false,
                None => wanted += n,
            }
        }
        // A team left off counts as 0.
        let short = self.teams.iter().skip(written.len()).any(|&held| held > 0);
        !short && wanted <= self.free
    }

    /// `written` with a count for each team and only the 1s after them.
    fn split(&self, written: &[usize]) -> (Vec<usize>, usize) {
        let t = self.teams.len();
        let mut teams: Vec<usize> = written.iter().take(t).copied().collect();
        teams.resize(t, 0);
        (teams, written.iter().skip(t).sum())
    }

    fn preset(&self, written: &[usize]) -> Preset {
        let (teams, alone) = self.split(written);
        Preset::setup(teams, alone)
    }
}

fn read(written: &str) -> Option<Written> {
    written.split('v').map(|n| n.trim().parse().ok()).collect()
}

/// Whether every team in it, a side alone counting as a team of one, has
/// as many sides.
fn even(written: &[usize]) -> bool {
    let mut counts = written.iter().filter(|&&n| n > 0);
    let first = counts.next();
    counts.all(|n| Some(n) == first)
}

/// How far its teams' counts, a side alone counting as a team of one,
/// are from their average rounded up, all told.
fn unevenness(written: &[usize]) -> usize {
    let counts: Vec<usize> = written.iter().copied().filter(|&n| n > 0).collect();
    if counts.is_empty() {
        return 0;
    }
    let average = counts.iter().sum::<usize>().div_ceil(counts.len());
    counts.iter().map(|&n| n.abs_diff(average)).sum()
}

/// The team setups worked out for a map, before ordering: with every side
/// free, each way of filling its teams in order, two or more apiece and
/// none bigger than the one before, then free-for-alls; with some held to
/// teams, as many on every team, made up from the free sides.
fn worked_out(held: &Held) -> Vec<Written> {
    let t = held.teams.len();
    let mut setups = Vec::new();
    if held.teams.iter().all(|&n| n == 0) {
        let all = held.free;
        let mut fillings = Vec::new();
        fill(t, all, all, &mut Vec::new(), &mut fillings);
        for teams in fillings {
            let over = all - teams.iter().sum::<usize>();
            let alone = match over {
                0 | 1 => 0..=0,
                n => 2..=n,
            };
            for n in alone {
                let mut written = teams.clone();
                written.resize(t.max(teams.len()), 0);
                written.extend(std::iter::repeat_n(1, n));
                setups.push(written);
            }
        }
        for n in 2..=all {
            let mut written = vec![0; t];
            written.extend(std::iter::repeat_n(1, n));
            setups.push(written);
        }
        return setups;
    }
    let most = held.teams.iter().copied().max().unwrap_or(0);
    for n in most.max(1).. {
        let wanted: usize = held.teams.iter().map(|&h| n - h).sum();
        if wanted > held.free {
            break;
        }
        let mut written = vec![n; t];
        written.extend(std::iter::repeat_n(1, held.free - wanted));
        setups.push(written);
    }
    setups
}

/// Every way of filling up to `teams` more teams from `left` sides, two or
/// more apiece and none bigger than `biggest`, after those in `so_far`.
fn fill(
    teams: usize,
    left: usize,
    biggest: usize,
    so_far: &mut Vec<usize>,
    all: &mut Vec<Written>,
) {
    if !so_far.is_empty() {
        all.push(so_far.clone());
    }
    if teams == 0 {
        return;
    }
    for n in (2..=biggest.min(left)).rev() {
        so_far.push(n);
        fill(teams - 1, left - n, n, so_far, all);
        so_far.pop();
    }
}

/// The team setups in the order the lobby lists them: the least uneven
/// first, then the shorter, those without teams first among the same,
/// then alphabetically, but one of a single character last. Only the even
/// ones where any is, and at most `most` of them.
fn ordered(held: &Held, setups: Vec<Written>, most: usize) -> Vec<Written> {
    let any_even = setups.iter().any(|w| even(w));
    let labels = Labels::default();
    let mut setups: Vec<(String, Written)> = (setups.into_iter())
        .filter(|w| !any_even || even(w))
        .map(|w| (held.preset(&w).label(&labels), w))
        .collect();
    setups.sort_by(|(a, wa), (b, wb)| {
        let key = |label: &String, w: &Written| {
            let short = label.chars().count() == 1;
            (short, unevenness(w), label.len(), label.contains('v'))
        };
        key(a, wa).cmp(&key(b, wb)).then_with(|| a.cmp(b))
    });
    setups.dedup_by(|a, b| a.1 == b.1);
    setups.truncate(most);
    setups.into_iter().map(|(_, w)| w).collect()
}

/// The sides on each of the map's teams that has any, by player id.
fn groups(players: &[Player]) -> Vec<Vec<u32>> {
    let teams = players
        .iter()
        .filter_map(|p| p.team)
        .max()
        .map_or(0, |t| t + 1);
    (0..teams)
        .map(|t| {
            let members = tgmap::sides(players).filter(|p| p.team == Some(t));
            members.map(|p| p.id).collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgmap::Relation;

    fn side(id: u32, team: Option<usize>) -> Player {
        Player {
            id,
            name: format!("kingdom_{id}"),
            color: "blue".into(),
            rgb: [1.0; 3],
            team,
            independent: false,
            playable: true,
            required: false,
            ai_profile: None,
            default_defeat: true,
            outcome: Default::default(),
            won_by_cities: false,
            resigned: false,
            nation: None,
            faction: None,
            relations: vec![Relation::Neutral; 6],
            team_relations: Vec::new(),
            stockpile: 0.0,
            default_stockpile: false,
            stockpile_bonus: 0.0,
            technologies: Vec::new(),
            handicap: None,
            barred: Vec::new(),
        }
    }

    /// As (2v2)Berlin has them: sides 1 and 2 on its second team, 3 and 4 on
    /// its first, and an independent.
    fn berlin() -> Vec<Player> {
        let mut civilians = side(9, None);
        civilians.independent = true;
        vec![
            side(1, Some(1)),
            side(2, Some(1)),
            civilians,
            side(3, Some(0)),
            side(4, Some(0)),
        ]
    }

    /// As AA's random maps have them: eight sides free to go on any of
    /// four teams.
    fn random() -> Vec<Player> {
        (1..=8).map(|id| side(id, None)).collect()
    }

    fn labels(presets: &[Preset]) -> Vec<String> {
        presets
            .iter()
            .map(|p| p.label(&Labels::default()))
            .collect()
    }

    #[test]
    fn labels_setups_as_the_game_does() {
        let shown = labels(&[
            Preset::Custom,
            Preset::setup(vec![4, 4, 0, 0], 0),
            Preset::setup(vec![3, 3], 2),
            Preset::free_for_all(3),
        ]);
        assert_eq!(shown, ["Custom", "4v4", "3v3v1v1", "3 Free For All"]);
    }

    #[test]
    fn offers_the_setups_worked_out_for_a_map_evenest_first() {
        let free = (2..=8).map(|n| format!("{n} Free For All"));
        let expected: Vec<String> = ["Custom", "4v4", "2v2v2v2"]
            .map(String::from)
            .into_iter()
            .chain(free)
            .chain(["7", "8"].map(String::from))
            .collect();
        assert_eq!(labels(&Preset::offered(&random(), 4, 20)), expected);
        // Held to teams, every team gets as many.
        assert_eq!(
            labels(&Preset::offered(&berlin(), 2, 20)),
            ["Custom", "2v2"]
        );
        // At most so many worked out.
        assert_eq!(Preset::offered(&random(), 4, 2).len(), 3);
        let mut mission = berlin();
        mission[0].playable = false;
        assert_eq!(Preset::offered(&mission, 2, 20), [Preset::Custom]);
    }

    #[test]
    fn lists_uneven_setups_where_none_is_even() {
        let held = Held {
            teams: vec![0, 0],
            free: 5,
        };
        let shown: Vec<String> = (ordered(&held, worked_out(&held), 20).iter())
            .map(|w| held.preset(w).label(&Labels::default()))
            .collect();
        assert!(shown.contains(&"5 Free For All".to_string()), "{shown:?}");
        let held = Held {
            teams: vec![3, 2],
            free: 0,
        };
        assert_eq!(worked_out(&held), Vec::<Written>::new());
    }

    #[test]
    fn a_map_is_made_for_its_own_teams() {
        assert_eq!(Preset::made_for(&berlin()), Preset::setup(vec![2, 2], 0));
        let loners = vec![side(1, None), side(2, None)];
        assert_eq!(Preset::made_for(&loners), Preset::Custom);
    }

    #[test]
    fn fills_each_team_from_its_own_sides_then_the_free_ones() {
        assert_eq!(
            Preset::setup(vec![2, 2], 0).arrange(&berlin()),
            Some(vec![vec![3, 4], vec![1, 2]])
        );
        assert_eq!(Preset::Custom.arrange(&berlin()), None);
        let mixed = vec![
            side(1, Some(0)),
            side(2, None),
            side(3, None),
            side(4, Some(1)),
        ];
        assert_eq!(
            Preset::setup(vec![2, 1], 1).arrange(&mixed),
            Some(vec![vec![1, 2], vec![4], vec![3]])
        );
        assert_eq!(
            Preset::setup(vec![3, 3], 2).arrange(&random()),
            Some(vec![vec![1, 2, 3], vec![4, 5, 6], vec![7], vec![8]])
        );
        assert_eq!(Preset::free_for_all(9).arrange(&random()), None);
    }

    #[test]
    fn counts_the_sides_on_each_team() {
        assert_eq!(Preset::Custom.teams(&berlin()), [2, 2]);
        assert_eq!(Preset::free_for_all(3).teams(&random()), [1, 1, 1]);
        let loners: Vec<Player> = [side(1, Some(0)), side(2, None)].into();
        assert_eq!(Preset::Custom.teams(&loners), [1, 1]);
    }

    #[test]
    fn reads_team_setups_as_games_advertise_them() {
        let random = random();
        let read = |w| Preset::from_written(w, &random, 4);
        assert_eq!(read("4v4"), Some(Preset::setup(vec![4, 4], 0)));
        assert_eq!(read("0v0v0v0v1v1"), Some(Preset::free_for_all(2)));
        assert_eq!(read("3v3v0v0v1v1"), Some(Preset::setup(vec![3, 3], 2)));
        // Each count up to the map's teams is a team's.
        assert_eq!(read("3v3v1v1"), Some(Preset::setup(vec![3, 3, 1, 1], 0)));
        // More sides than the map has, or more than one alone in a place.
        assert_eq!(read("5v5"), None);
        assert_eq!(read("0v0v0v0v2"), None);
        assert_eq!(read("four"), None);
        // Berlin's teams hold two sides each, so no fewer.
        let read = |w| Preset::from_written(w, &berlin(), 2);
        assert_eq!(read("2v2"), Some(Preset::setup(vec![2, 2], 0)));
        assert_eq!(read("1v1"), None);
        assert_eq!(read("2"), None);
    }

    #[test]
    fn writes_team_setups_as_they_read() {
        let random = random();
        for preset in [
            Preset::setup(vec![4, 4], 0),
            Preset::setup(vec![3, 3], 2),
            Preset::free_for_all(2),
        ] {
            let written = preset.written(&random, 4);
            assert_eq!(Preset::from_written(&written, &random, 4), Some(preset));
        }
        assert_eq!(Preset::free_for_all(2).written(&random, 4), "0v0v0v0v1v1");
        assert_eq!(Preset::Custom.written(&berlin(), 2), "2v2");
    }

    #[test]
    fn falls_back_to_the_first_setup_taking_the_most_sides() {
        assert_eq!(
            Preset::fallback(&random(), 4, 20),
            Preset::setup(vec![4, 4], 0)
        );
        assert_eq!(
            Preset::fallback(&berlin(), 2, 20),
            Preset::setup(vec![2, 2], 0)
        );
    }

    #[test]
    fn only_setups_a_lobby_could_list_are_taken_from_another_machine() {
        let sent = |preset: &Preset| postcard::to_stdvec(preset).unwrap();
        let taken = |bytes: &[u8]| postcard::from_bytes::<Preset>(bytes).ok();
        for preset in Preset::offered(&random(), 4, 20) {
            assert_eq!(taken(&sent(&preset)), Some(preset));
        }
        let none = Preset::Setup {
            teams: vec![3, 0],
            alone: 0,
        };
        assert_eq!(taken(&sent(&none)), None);
        let huge = Preset::Setup {
            teams: vec![usize::MAX, 2],
            alone: 0,
        };
        assert_eq!(taken(&sent(&huge)), None);
        assert_eq!(taken(&sent(&Preset::free_for_all(1))), None);
    }
}
