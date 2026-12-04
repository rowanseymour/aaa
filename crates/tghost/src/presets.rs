//! The ways a lobby can arrange a map's sides into teams: as the map has
//! them, so many equal teams, or everyone for themselves.

use serde::{Deserialize, Serialize};
use tgmap::Player;

/// The most sides a match has.
const MOST: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Sent")]
pub enum Preset {
    #[default]
    /// The teams the map was made with, every side playing.
    Custom,
    /// So many teams of so many sides.
    Teams { teams: usize, size: usize },
    /// So many sides, each on its own.
    FreeForAll(usize),
}

/// A [`Preset`] as it comes from another machine, taken only where it's
/// one the lobby lists, so that a host can't have a guest arrange sides
/// in teams of none or of more than any map has.
#[derive(Deserialize)]
enum Sent {
    Custom,
    Teams { teams: usize, size: usize },
    FreeForAll(usize),
}

impl TryFrom<Sent> for Preset {
    type Error = &'static str;

    fn try_from(sent: Sent) -> Result<Preset, &'static str> {
        let preset = match sent {
            Sent::Custom => Preset::Custom,
            Sent::Teams { teams, size } => Preset::Teams { teams, size },
            Sent::FreeForAll(n) => Preset::FreeForAll(n),
        };
        match Preset::all().any(|p| p == preset) {
            true => Ok(preset),
            false => Err("no such team setup"),
        }
    }
}

impl Preset {
    /// Every preset, in the order the lobby lists them.
    pub fn all() -> impl Iterator<Item = Preset> {
        let teams = [(2, 2), (2, 3), (2, 4), (3, 2), (4, 2)]
            .map(|(teams, size)| Preset::Teams { teams, size });
        std::iter::once(Preset::Custom)
            .chain(teams)
            .chain((2..=MOST).map(Preset::FreeForAll))
    }

    /// E.g. `2v2v2` or `3 Free For All`.
    pub fn label(self) -> String {
        match self {
            Preset::Custom => "Custom".into(),
            Preset::Teams { teams, size } => vec![size.to_string(); teams].join("v"),
            Preset::FreeForAll(n) => format!("{n} Free For All"),
        }
    }

    /// How many of a map's `players` are on each team played as this, as
    /// Game Info gives the setup: as the map has them for
    /// [`Preset::Custom`], each side without a team alone.
    pub fn teams(self, players: &[Player]) -> Vec<u32> {
        let teams = self.arrange(players).unwrap_or_else(|| {
            let loners = tgmap::sides(players).filter(|p| p.team.is_none());
            groups(players)
                .into_iter()
                .chain(loners.map(|p| vec![p.id]))
                .collect()
        });
        teams.iter().map(|t| t.len() as u32).collect()
    }

    /// The sides it takes; none for [`Preset::Custom`], which takes them all.
    fn sides(self) -> Option<usize> {
        match self {
            Preset::Custom => None,
            Preset::Teams { teams, size } => Some(teams * size),
            Preset::FreeForAll(n) => Some(n),
        }
    }

    /// The presets a map's `players` can be played as: any that has enough
    /// sides, unless some side is the computer's alone, as in a mission,
    /// which is played only as made.
    pub fn offered(players: &[Player]) -> Vec<Preset> {
        let sides: Vec<_> = tgmap::sides(players).collect();
        let fixed = sides.iter().any(|p| !p.playable);
        Preset::all()
            .filter(|p| match p.sides() {
                None => true,
                Some(n) => !fixed && n <= sides.len(),
            })
            .collect()
    }

    /// The preset a map is made for: equal teams holding all its sides, else
    /// [`Preset::Custom`].
    pub fn made_for(players: &[Player]) -> Preset {
        let groups = groups(players);
        let size = groups.first().map_or(0, Vec::len);
        let made = Preset::Teams {
            teams: groups.len(),
            size,
        };
        let even = groups.iter().all(|g| g.len() == size);
        let teamed = tgmap::sides(players).all(|p| p.team.is_some());
        match teamed && even && Preset::offered(players).contains(&made) {
            true => made,
            false => Preset::Custom,
        }
    }

    /// The teams it puts the map's sides in, by player id; `None` for
    /// [`Preset::Custom`], or where there aren't enough sides. It keeps
    /// to the map's own teams where they're big enough, as the map's start
    /// locations are laid out for them.
    pub fn arrange(self, players: &[Player]) -> Option<Vec<Vec<u32>>> {
        let groups = groups(players);
        let loners = tgmap::sides(players).filter(|p| p.team.is_none());
        let loners: Vec<u32> = loners.map(|p| p.id).collect();
        let arranged: Vec<Vec<u32>> = match self {
            Preset::Custom => return None,
            Preset::Teams { teams, size } => {
                let big: Vec<&Vec<u32>> = groups.iter().filter(|g| g.len() >= size).collect();
                match big.len() >= teams {
                    true => big[..teams].iter().map(|g| g[..size].to_vec()).collect(),
                    false => {
                        let all: Vec<u32> = groups.concat().into_iter().chain(loners).collect();
                        all.chunks(size).take(teams).map(<[u32]>::to_vec).collect()
                    }
                }
            }
            // A side from each of the map's teams in turn, so they start
            // apart.
            Preset::FreeForAll(n) => {
                let mut groups = groups;
                groups.extend(loners.into_iter().map(|id| vec![id]));
                let deepest = groups.iter().map(Vec::len).max().unwrap_or(0);
                (0..deepest)
                    .flat_map(|i| groups.iter().filter_map(move |g| g.get(i)))
                    .take(n)
                    .map(|&id| vec![id])
                    .collect()
            }
        };
        let full = arranged.iter().map(Vec::len).sum::<usize>() == self.sides()?;
        full.then_some(arranged)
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
}

fn read(written: &str) -> Option<Written> {
    written.split('v').map(|n| n.trim().parse().ok()).collect()
}

/// As shown: without its 0s, and with no teams as so many for themselves.
fn shown(held: &Held, written: &[usize]) -> String {
    let (teams, alone) = held.split(written);
    if teams.iter().all(|&n| n == 0) {
        return Preset::FreeForAll(alone).label();
    }
    let counts = written.iter().filter(|&&n| n > 0);
    counts.map(usize::to_string).collect::<Vec<_>>().join("v")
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
/// then alphabetically, but one of a single character last.
fn ordered(held: &Held, setups: Vec<Written>, most: usize) -> Vec<Written> {
    let any_even = setups.iter().any(|w| even(w));
    let mut setups: Vec<(String, Written)> = (setups.into_iter())
        .filter(|w| !any_even || even(w))
        .map(|w| (shown(held, &w), w))
        .collect();
    setups.sort_by(|(a, wa), (b, wb)| {
        let key = |label: &String, w: &Written| {
            (
                label.chars().count() == 1,
                unevenness(w),
                label.len(),
                label.contains('v'),
            )
        };
        key(a, wa).cmp(&key(b, wb)).then_with(|| a.cmp(b))
    });
    setups.truncate(most);
    setups.into_iter().map(|(_, w)| w).collect()
}

impl Preset {
    /// The preset playing a map's `players`, with `teams` teams, as
    /// `written` has them, if it fits the map and is one the lobby plays.
    pub fn from_written(written: &str, players: &[Player], teams: usize) -> Option<Preset> {
        let held = Held::of(players, teams);
        let written = read(written)?;
        if !held.fit(&written) {
            return None;
        }
        Preset::from_fitting(&held, &written, players)
    }

    fn from_fitting(held: &Held, written: &[usize], players: &[Player]) -> Option<Preset> {
        let (counts, alone) = held.split(written);
        let preset = if counts == held.teams && alone == held.free {
            return Some(Preset::made_for(players));
        } else if counts.iter().all(|&n| n == 0) {
            Preset::FreeForAll(alone)
        } else {
            let teams = counts.iter().take_while(|&&n| n > 0).count();
            let size = counts[0];
            let same = counts[..teams].iter().all(|&n| n == size);
            let rest = counts[teams..].iter().all(|&n| n == 0);
            if alone > 0 || !same || !rest {
                return None;
            }
            Preset::Teams { teams, size }
        };
        let offered = Preset::offered(players).contains(&preset);
        (offered && preset.arrange(players).is_some()).then_some(preset)
    }

    /// As games advertise it, for a map's `players` with `teams` teams.
    pub fn written(self, players: &[Player], teams: usize) -> String {
        let held = Held::of(players, teams);
        let written: Written = match self {
            Preset::Custom => {
                let alone = std::iter::repeat_n(1, held.free);
                held.teams.iter().copied().chain(alone).collect()
            }
            Preset::Teams { teams, size } => vec![size; teams],
            Preset::FreeForAll(n) => {
                let alone = std::iter::repeat_n(1, n);
                std::iter::repeat_n(0, held.teams.len())
                    .chain(alone)
                    .collect()
            }
        };
        let counts: Vec<String> = written.iter().map(usize::to_string).collect();
        counts.join("v")
    }

    /// The preset a lobby falls back to for a map's `players`, with
    /// `teams` teams, as nothing remembered fits: among the setups worked
    /// out for it, at most `most` of them, in order, the first, or a later
    /// one taking more sides before any that takes fewer.
    pub fn fallback(players: &[Player], teams: usize, most: usize) -> Preset {
        let held = Held::of(players, teams);
        let setups = ordered(&held, worked_out(&held), most);
        let mut playable = (setups.iter()).filter_map(|w| {
            Some((
                Preset::from_fitting(&held, w, players)?,
                w.iter().sum::<usize>(),
            ))
        });
        let Some(mut picked) = playable.next() else {
            return Preset::made_for(players);
        };
        for (preset, sides) in playable {
            if sides < picked.1 {
                break;
            }
            if sides > picked.1 {
                picked = (preset, sides);
            }
        }
        picked.0
    }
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

    #[test]
    fn labels_presets_as_the_game_does() {
        let labels: Vec<String> = Preset::all().map(Preset::label).collect();
        assert_eq!(
            labels[..8],
            [
                "Custom",
                "2v2",
                "3v3",
                "4v4",
                "2v2v2",
                "2v2v2v2",
                "2 Free For All",
                "3 Free For All"
            ]
        );
    }

    #[test]
    fn offers_presets_with_enough_sides() {
        let offered: Vec<String> = Preset::offered(&berlin())
            .into_iter()
            .map(Preset::label)
            .collect();
        assert_eq!(
            offered,
            [
                "Custom",
                "2v2",
                "2 Free For All",
                "3 Free For All",
                "4 Free For All"
            ]
        );
        let mut mission = berlin();
        mission[0].playable = false;
        assert_eq!(Preset::offered(&mission), [Preset::Custom]);
    }

    #[test]
    fn a_map_is_made_for_its_own_teams() {
        assert_eq!(
            Preset::made_for(&berlin()),
            Preset::Teams { teams: 2, size: 2 }
        );
        let loners = vec![side(1, None), side(2, None)];
        assert_eq!(Preset::made_for(&loners), Preset::Custom);
    }

    #[test]
    fn arranges_sides_on_the_maps_own_teams() {
        let two_v_two = Preset::Teams { teams: 2, size: 2 };
        assert_eq!(
            two_v_two.arrange(&berlin()),
            Some(vec![vec![3, 4], vec![1, 2]])
        );
        // One from each team in turn.
        assert_eq!(
            Preset::FreeForAll(3).arrange(&berlin()),
            Some(vec![vec![3], vec![1], vec![4]])
        );
        assert_eq!(Preset::Custom.arrange(&berlin()), None);
        assert_eq!(Preset::FreeForAll(5).arrange(&berlin()), None);
    }

    #[test]
    fn counts_the_sides_on_each_team() {
        assert_eq!(Preset::Custom.teams(&berlin()), [2, 2]);
        assert_eq!(Preset::FreeForAll(3).teams(&berlin()), [1, 1, 1]);
        let loners: Vec<Player> = [side(1, Some(0)), side(2, None)].into();
        assert_eq!(Preset::Custom.teams(&loners), [1, 1]);
    }

    #[test]
    fn deals_sides_out_where_the_maps_teams_are_too_small() {
        let loners: Vec<Player> = (1..=4).map(|id| side(id, None)).collect();
        let two_v_two = Preset::Teams { teams: 2, size: 2 };
        assert_eq!(
            two_v_two.arrange(&loners),
            Some(vec![vec![1, 2], vec![3, 4]])
        );
        let three = vec![
            side(1, Some(0)),
            side(2, Some(0)),
            side(3, Some(0)),
            side(4, Some(1)),
        ];
        let pairs = Preset::Teams { teams: 2, size: 2 };
        assert_eq!(pairs.arrange(&three), Some(vec![vec![1, 2], vec![3, 4]]));
    }

    /// As AA's random maps have them: eight sides free to go on any of
    /// four teams.
    fn random() -> Vec<Player> {
        (1..=8).map(|id| side(id, None)).collect()
    }

    #[test]
    fn reads_team_setups_as_games_advertise_them() {
        let random = random();
        let read = |w| Preset::from_written(w, &random, 4);
        assert_eq!(read("4v4"), Some(Preset::Teams { teams: 2, size: 4 }));
        assert_eq!(read("2v2v2v2"), Some(Preset::Teams { teams: 4, size: 2 }));
        assert_eq!(read("0v0v0v0v1v1"), Some(Preset::FreeForAll(2)));
        // More sides than the map has, or more than one alone in a place.
        assert_eq!(read("5v5"), None);
        assert_eq!(read("0v0v0v0v2"), None);
        assert_eq!(read("four"), None);
        // Fits, but isn't one the lobby plays.
        assert_eq!(read("3v3v1v1"), None);
        // Berlin's teams hold two sides each, so no fewer.
        let read = |w| Preset::from_written(w, &berlin(), 2);
        assert_eq!(read("2v2"), Some(Preset::Teams { teams: 2, size: 2 }));
        assert_eq!(read("1v1"), None);
        assert_eq!(read("2"), None);
    }

    #[test]
    fn writes_team_setups_as_they_read() {
        let random = random();
        for preset in [Preset::Teams { teams: 2, size: 4 }, Preset::FreeForAll(2)] {
            let written = preset.written(&random, 4);
            assert_eq!(Preset::from_written(&written, &random, 4), Some(preset));
        }
        assert_eq!(Preset::FreeForAll(2).written(&random, 4), "0v0v0v0v1v1");
        assert_eq!(Preset::Custom.written(&berlin(), 2), "2v2");
    }

    #[test]
    fn works_out_a_maps_team_setups_evenest_first() {
        let held = Held::of(&random(), 4);
        let labels: Vec<String> = (ordered(&held, worked_out(&held), 20).iter())
            .map(|w| shown(&held, w))
            .collect();
        let free = (2..=8).map(|n| format!("{n} Free For All"));
        let expected: Vec<String> = ["4v4", "2v2v2v2"]
            .map(String::from)
            .into_iter()
            .chain(free)
            .chain(["7", "8"].map(String::from))
            .collect();
        assert_eq!(labels, expected);
        // Held to teams, every team gets as many.
        let held = Held::of(&berlin(), 2);
        assert_eq!(worked_out(&held), [vec![2, 2]]);
    }

    #[test]
    fn falls_back_to_the_first_setup_taking_the_most_sides() {
        assert_eq!(
            Preset::fallback(&random(), 4, 20),
            Preset::Teams { teams: 2, size: 4 }
        );
        assert_eq!(
            Preset::fallback(&berlin(), 2, 20),
            Preset::Teams { teams: 2, size: 2 }
        );
    }

    #[test]
    fn only_the_presets_listed_are_taken_from_another_machine() {
        let sent = |preset: Preset| postcard::to_stdvec(&preset).unwrap();
        let taken = |bytes: &[u8]| postcard::from_bytes::<Preset>(bytes).ok();
        for preset in Preset::all() {
            assert_eq!(taken(&sent(preset)), Some(preset));
        }
        let none = Preset::Teams { teams: 3, size: 0 };
        assert_eq!(taken(&sent(none)), None);
        assert_eq!(taken(&sent(Preset::FreeForAll(usize::MAX))), None);
    }
}
