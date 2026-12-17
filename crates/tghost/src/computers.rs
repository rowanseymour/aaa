//! The computer players a match's host runs, each playing by its side's
//! profile.

use std::collections::BTreeMap;
use std::sync::Arc;

use tgdata::sai::Profile;
use tgdata::{GameData, Id, Sai};
use tgsim::{ComputerPlayer, Planner};

use crate::Setup;

/// The profiles a match's computer players play by.
#[derive(Debug, Clone, Default)]
pub struct Profiles {
    /// Each side's chosen at launch, by player id.
    chosen: BTreeMap<u32, Arc<Profile>>,
    /// What those go by, by player id.
    names: BTreeMap<u32, String>,
    /// Those a side with none chosen may be given, one at random.
    others: Vec<Arc<Profile>>,
    /// What those go by, in the same order.
    other_names: Vec<String>,
    /// What a computer player taking each side over mid-match plays by, by
    /// player id, with the name the profile goes by.
    taking_over: BTreeMap<u32, (Arc<Profile>, String)>,
    /// Every side a computer player may come to play, by player id: those
    /// chosen for and any taken over or left to chance.
    sides: Vec<u32>,
}

impl Profiles {
    /// Reads the profiles of `chosen` and `taking_over`, by player id, and
    /// the public ones, out of `sais`.
    pub fn new(
        game: &GameData,
        chosen_ids: &BTreeMap<u32, Id>,
        taking_over: &BTreeMap<u32, Id>,
        sais: &[Sai],
    ) -> Profiles {
        let drawable: Vec<&Sai> = sais.iter().filter(|s| s.drawable()).collect();
        let ids: Vec<&Id> = (chosen_ids.values().chain(taking_over.values()))
            .chain(drawable.iter().map(|s| &s.id))
            .collect();
        let read: Vec<Arc<Profile>> = game
            .profiles(ids.iter().copied())
            .into_iter()
            .map(Arc::new)
            .collect();
        let find = |id: &Id| read.iter().find(|p| p.id == *id).cloned();
        let chosen = (chosen_ids.iter())
            .filter_map(|(&p, id)| Some((p, find(id)?)))
            .collect();
        let (others, other_names) = (drawable.iter())
            .filter_map(|s| Some((find(&s.id)?, s.name.clone())))
            .unzip();
        let named = |id: &Id| sais.iter().find(|s| s.id == *id).map(|s| s.name.clone());
        let names = (chosen_ids.iter())
            .filter_map(|(&p, id)| Some((p, named(id)?)))
            .collect();
        let mut sides: Vec<u32> = chosen_ids
            .keys()
            .chain(taking_over.keys())
            .copied()
            .collect();
        sides.sort_unstable();
        sides.dedup();
        let taking_over = (taking_over.iter())
            .filter_map(|(&p, id)| Some((p, (find(id)?, named(id)?))))
            .collect();
        Profiles {
            chosen,
            names,
            others,
            other_names,
            taking_over,
            sides,
        }
    }

    /// Profiles of their own, for tests.
    #[cfg(test)]
    fn of(chosen: BTreeMap<u32, Arc<Profile>>, others: Vec<Arc<Profile>>) -> Profiles {
        Profiles {
            sides: chosen.keys().copied().collect(),
            chosen,
            names: BTreeMap::new(),
            other_names: others.iter().map(|p| p.id.to_string()).collect(),
            others,
            taking_over: BTreeMap::new(),
        }
    }

    /// The computer player for side `player` of the match `setup` set up:
    /// one by the profile chosen for it, else one at random, else one that
    /// gives no orders.
    pub fn player(&self, setup: &Setup, player: u32) -> Box<dyn ComputerPlayer> {
        let seed = seed(setup, player);
        self.planner(self.profile(seed, player), seed, player)
    }

    /// What the profile chosen at launch for each side with one goes by,
    /// by player id.
    pub fn names(&self) -> &BTreeMap<u32, String> {
        &self.names
    }

    /// What the profile side `player` of the match `setup` set up plays by
    /// goes by: the one chosen at launch, else the one drawn for it, which
    /// a computer player on "Random" is named after
    /// ([multiplayer#computer-player-names]).
    ///
    /// [multiplayer#computer-player-names]: ../../../docs/spec/multiplayer.toml
    pub fn name(&self, setup: &Setup, player: u32) -> Option<String> {
        if self.chosen.contains_key(&player) {
            return self.names.get(&player).cloned();
        }
        let drawn = self.drawn(seed(setup, player))?;
        self.other_names.get(drawn).cloned()
    }

    /// The computer player that takes side `player` of the match `setup`
    /// set up over mid-match, with a fresh plan, and the name of the
    /// profile it plays by; one that gives no orders, and no name, where
    /// the side has none.
    pub fn taker(&self, setup: &Setup, player: u32) -> (Box<dyn ComputerPlayer>, Option<String>) {
        let taking_over = self.taking_over.get(&player);
        let profile = taking_over.map(|(profile, _)| profile.clone());
        let name = taking_over.map(|(_, name)| name.clone());
        (self.planner(profile, seed(setup, player), player), name)
    }

    /// Side `player`'s computer player, playing by `profile` and drawing
    /// its chances from `seed`; one that gives no orders without one.
    fn planner(
        &self,
        profile: Option<Arc<Profile>>,
        seed: u64,
        player: u32,
    ) -> Box<dyn ComputerPlayer> {
        match profile {
            Some(profile) => Box::new(Planner::new(profile, seed, self.offset(player))),
            None => Box::new(tgsim::Idle),
        }
    }

    /// How far into a period side `player`'s computer player plans its
    /// second time early: the i-th of the n chosen for at launch by
    /// i / (n + 1) of one ([computer-players#think-staggering]). Any other
    /// side, given one at random or taken over, takes the midpoint of a gap
    /// between those, in side order, then of the gaps left, so that it
    /// shares no offset with any computer player and stays well clear of
    /// them whichever sides come to have one.
    ///
    /// [computer-players#think-staggering]: ../../../docs/spec/computer-players.toml
    fn offset(&self, player: u32) -> f32 {
        let n = self.chosen.len();
        if let Some(i) = self.chosen.keys().position(|&p| p == player) {
            return (i + 1) as f32 / (n + 1) as f32;
        }
        let mut rest = self.sides.iter().filter(|p| !self.chosen.contains_key(p));
        let mut j = rest.position(|&p| p == player).unwrap_or(self.sides.len());
        let mut gaps = n + 1;
        while j >= gaps {
            j -= gaps;
            gaps *= 2;
        }
        (2 * j + 1) as f32 / (2 * gaps) as f32
    }

    /// The profile side `player` plays by, drawn by `seed` where none was
    /// chosen for it.
    fn profile(&self, seed: u64, player: u32) -> Option<Arc<Profile>> {
        (self.chosen.get(&player).cloned()).or_else(|| Some(self.others[self.drawn(seed)?].clone()))
    }

    /// Which of the others `seed` draws; none where there are none.
    fn drawn(&self, seed: u64) -> Option<usize> {
        let n = self.others.len();
        (n > 0).then(|| (seed % n as u64) as usize)
    }
}

/// What side `player`'s computer player draws its chances from.
fn seed(setup: &Setup, player: u32) -> u64 {
    setup.seed ^ u64::from(player).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str) -> Arc<Profile> {
        Arc::new(Profile {
            id: Id::from(id),
            name: id.into(),
            ego_fuzziness: 0.0,
            max_ge_commands: 100,
            max_rai_commands: 40,
            command_max_delay: 0.05,
            command_max_total_delay: 5.0,
            plan_gap: 2.0,
            react_gap: 0.2,
            strength_refresh: 10.0,
            moods: Vec::new(),
            sends_air_attacks: true,
            stops_when_lost: false,
            explored_share: 0.1,
        })
    }

    #[test]
    fn a_side_plays_by_its_chosen_profile_else_one_at_random() {
        let profiles = Profiles::of(
            [(2, profile("konev_sai"))].into(),
            vec![profile("patton_sai"), profile("rommel_sai")],
        );
        let id = |p: Option<Arc<Profile>>| p.map(|p| p.id.to_string());
        assert_eq!(id(profiles.profile(7, 2)), Some("konev_sai".into()));
        assert_eq!(id(profiles.profile(7, 3)), Some("rommel_sai".into()));
        assert_eq!(id(profiles.profile(8, 3)), Some("patton_sai".into()));
        assert_eq!(id(Profiles::default().profile(7, 3)), None);
    }

    #[test]
    fn a_side_on_random_is_named_after_the_profile_drawn_for_it() {
        let profiles = Profiles::of(
            [(2, profile("konev_sai"))].into(),
            vec![profile("patton_sai"), profile("rommel_sai")],
        );
        let setup = Setup::default();
        let drawn = profiles.profile(seed(&setup, 3), 3).unwrap();
        assert_eq!(profiles.name(&setup, 3), Some(drawn.id.to_string()));
        // One chosen goes by its own name, which these profiles haven't.
        assert_eq!(profiles.name(&setup, 2), None);
        assert_eq!(Profiles::default().name(&setup, 3), None);
    }

    #[test]
    fn a_side_taken_over_plays_by_its_own_profile_not_the_one_chosen() {
        let mut profiles = Profiles::of([(2, profile("konev_sai"))].into(), Vec::new());
        let taking_over = (profile("zhukov_sai"), "Zhukov AI".to_string());
        profiles.taking_over.insert(2, taking_over);
        let setup = Setup::default();
        assert_eq!(profiles.taker(&setup, 2).1.as_deref(), Some("Zhukov AI"));
        assert_eq!(profiles.taker(&setup, 3).1, None);
    }

    #[test]
    fn sides_left_to_chance_or_taken_over_share_no_offset() {
        let mut profiles = Profiles::of(
            [(2, profile("konev_sai")), (4, profile("zhukov_sai"))].into(),
            vec![profile("patton_sai")],
        );
        profiles.sides = vec![1, 2, 3, 4, 5];
        let offsets: Vec<f32> = (1..=5).map(|p| profiles.offset(p)).collect();
        // The two chosen for at launch are a third of a period apart.
        assert_eq!((offsets[1], offsets[3]), (1.0 / 3.0, 2.0 / 3.0));
        // The rest halve the gaps: first the outer two, then the next.
        assert_eq!(
            (offsets[0], offsets[2], offsets[4]),
            (1.0 / 6.0, 0.5, 5.0 / 6.0)
        );
        let mut more = Profiles::of([(2, profile("konev_sai"))].into(), Vec::new());
        more.sides = (1..=8).collect();
        let mut offsets: Vec<f32> = (1..=8).map(|p| more.offset(p)).collect();
        offsets.sort_by(f32::total_cmp);
        // However many, no two closer than a sixteenth of a period.
        assert!(offsets.windows(2).all(|w| w[1] - w[0] >= 1.0 / 16.0));
    }
}
