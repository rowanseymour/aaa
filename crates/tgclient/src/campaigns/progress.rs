//! How far each campaign has got, kept in the original's progress files,
//! one per campaign, laid out as `docs/formats/rcs.ksy` describes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use tgdata::Id;

const EXTENSION: &str = "rcs";

/// A mission's state as the files hold it. Others may be read, and are
/// kept as they are.
pub(crate) const OPEN: u32 = 0;
pub(crate) const LOCKED: u32 = 1;
pub(crate) const COMPLETE: u32 = 2;

/// One campaign's progress, as its file holds it.
#[derive(Clone, PartialEq, Debug)]
struct Reached {
    /// Non-zero until the campaign's complete.
    incomplete: u32,
    /// Each mission's state, in the campaign's order.
    states: Vec<u32>,
    /// The difficulty's place in the data's list of them.
    difficulty: usize,
}

impl Reached {
    /// A campaign not yet played: its first mission open.
    fn fresh(missions: usize, difficulty: usize) -> Reached {
        let state = |i| if i == 0 { OPEN } else { LOCKED };
        Reached {
            incomplete: 1,
            states: (0..missions).map(state).collect(),
            difficulty,
        }
    }

    /// What `bytes` say of campaign `id`, which has `missions`; none where
    /// they're another campaign's, or of a version not known here. What a
    /// file cut short leaves out is taken as open, or at `default`.
    fn read(
        bytes: &[u8],
        id: &str,
        missions: usize,
        levels: usize,
        default: usize,
    ) -> Option<Reached> {
        let mut at = Bytes(bytes);
        if at.u32()? != 0 {
            return None;
        }
        let length = at.u16()?;
        let units: Option<Vec<u16>> = (0..length).map(|_| at.u16()).collect();
        if !String::from_utf16(&units?).ok()?.eq_ignore_ascii_case(id) {
            return None;
        }
        let incomplete = at.u32().unwrap_or(1);
        let mut states = Vec::with_capacity(missions);
        for _ in 0..missions {
            match at.u32() {
                Some(0) | None => states.push(at.u32().unwrap_or(OPEN)),
                Some(_) => return None,
            }
        }
        // Read as the files write it, which a negative one would be.
        let last = levels.saturating_sub(1) as i64;
        let difficulty = at
            .u32()
            .map_or(default, |d| (d as i32 as i64).clamp(0, last) as usize);
        Some(Reached {
            incomplete,
            states,
            difficulty,
        })
    }

    fn bytes(&self, id: &str) -> Vec<u8> {
        let units: Vec<u16> = id.encode_utf16().collect();
        let mut out = Vec::new();
        out.extend(0u32.to_le_bytes());
        out.extend((units.len() as u16).to_le_bytes());
        units.iter().for_each(|u| out.extend(u.to_le_bytes()));
        out.extend(self.incomplete.to_le_bytes());
        for state in &self.states {
            out.extend(0u32.to_le_bytes());
            out.extend(state.to_le_bytes());
        }
        out.extend((self.difficulty as u32).to_le_bytes());
        out
    }
}

/// Little-endian values read off the front of a file.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
}

/// The campaigns' progress files, and what they hold. Each is read the
/// first time its campaign's needed, and kept from then on.
#[derive(Resource, Default, Debug)]
pub(crate) struct Progress {
    /// None where progress isn't kept.
    folder: Option<PathBuf>,
    /// The difficulties, in the data's order, and the place of the one a
    /// campaign starts at.
    levels: Vec<Id>,
    default: usize,
    read: BTreeMap<String, Reached>,
    /// The difficulty chosen for each campaign this run, kept only once
    /// its progress is next written.
    chosen: BTreeMap<String, usize>,
    /// The mission of each campaign last selected this run; its first
    /// where there's none.
    selected: BTreeMap<String, usize>,
}

impl Progress {
    /// What's kept in `folder` beside the options file at `options`, at
    /// the difficulties `levels`, a campaign starting at `default`.
    pub(crate) fn beside(
        options: Option<&Path>,
        folder: Option<&str>,
        levels: Vec<Id>,
        default: &Id,
    ) -> Progress {
        Progress {
            folder: options
                .and_then(Path::parent)
                .zip(folder)
                .map(|(d, f)| d.join(f)),
            default: levels.iter().position(|l| l == default).unwrap_or(0),
            levels,
            ..Progress::default()
        }
    }

    /// The folder `campaign`'s saves are kept in.
    pub(crate) fn saves(&self, campaign: &str) -> Option<PathBuf> {
        self.folder.as_ref().map(|f| f.join(campaign))
    }

    fn path(&self, campaign: &str) -> Option<PathBuf> {
        let file = Path::new(campaign).with_extension(EXTENSION);
        self.folder.as_ref().map(|f| f.join(file))
    }

    /// Reads the file of `campaign`, which has `missions`, if it isn't
    /// read already. One that's missing, or doesn't read as its, starts the
    /// campaign afresh, and a missing one is written so at once.
    pub(crate) fn need(&mut self, campaign: &Id, missions: usize) {
        let id = campaign.as_str();
        if self.read.contains_key(id) {
            return;
        }
        let path = self.path(id);
        let bytes = path.as_ref().map(std::fs::read);
        let read = match &bytes {
            Some(Ok(bytes)) => {
                let read = Reached::read(bytes, id, missions, self.levels.len(), self.default);
                if read.is_none() {
                    warn!(
                        "{}: not {id}'s progress; starting it afresh",
                        path.as_ref().unwrap().display()
                    );
                }
                read
            }
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
                warn!(
                    "{}: {e}; starting {id} afresh",
                    path.as_ref().unwrap().display()
                );
                None
            }
            _ => None,
        };
        let missing = matches!(&bytes, Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound);
        let reached = read.unwrap_or_else(|| Reached::fresh(missions, self.default));
        self.read.insert(id.to_string(), reached);
        if missing {
            self.write(campaign);
        }
    }

    /// Writes `campaign`'s file, with the difficulty chosen for it.
    fn write(&mut self, campaign: &Id) {
        let chosen = self.chosen.get(campaign.as_str()).copied();
        let path = self.path(campaign.as_str());
        let Some(reached) = self.read.get_mut(campaign.as_str()) else {
            return;
        };
        reached.difficulty = chosen.unwrap_or(reached.difficulty);
        let Some(path) = path else {
            return;
        };
        let bytes = reached.bytes(campaign.as_str());
        if let Err(e) = crate::saved::write_whole(&path, &bytes) {
            warn!("{}: {e}", path.display());
        }
    }

    /// Mission `mission` of `campaign`'s state; that of a fresh campaign
    /// where its file isn't read.
    pub(crate) fn state(&self, campaign: &Id, mission: usize) -> u32 {
        match self.read.get(campaign.as_str()) {
            Some(reached) => reached.states.get(mission).copied().unwrap_or(LOCKED),
            None if mission == 0 => OPEN,
            None => LOCKED,
        }
    }

    /// Whether `campaign` is complete.
    pub(crate) fn complete(&self, campaign: &Id) -> bool {
        self.read
            .get(campaign.as_str())
            .is_some_and(|r| r.incomplete == 0)
    }

    /// The difficulty `campaign` is played at.
    pub(crate) fn difficulty(&self, campaign: &Id) -> Option<Id> {
        let place = (self.chosen.get(campaign.as_str()).copied())
            .or_else(|| self.read.get(campaign.as_str()).map(|r| r.difficulty))
            .unwrap_or(self.default);
        self.levels.get(place).cloned()
    }

    /// Marks mission `mission` of `campaign` complete, which opens the
    /// one after it, and completes the campaign if it's the last. One
    /// complete already changes nothing, but is written all the same.
    pub(crate) fn completed(&mut self, campaign: &Id, mission: usize) {
        if let Some(reached) = self.read.get_mut(campaign.as_str())
            && reached.states.get(mission) == Some(&OPEN)
        {
            reached.states[mission] = COMPLETE;
            match reached.states.get_mut(mission + 1) {
                Some(next) if *next == LOCKED => *next = OPEN,
                Some(_) => {}
                None => reached.incomplete = 0,
            }
        }
        self.write(campaign);
    }

    /// Marks every mission of `campaign` complete, and so the campaign.
    pub(crate) fn all_completed(&mut self, campaign: &Id) {
        if let Some(reached) = self.read.get_mut(campaign.as_str()) {
            reached.states.fill(COMPLETE);
            reached.incomplete = 0;
        }
        self.write(campaign);
    }

    /// Notes `difficulty` as chosen for `campaign`, without writing it.
    pub(crate) fn choose(&mut self, campaign: &Id, difficulty: &Id) {
        if let Some(place) = self.levels.iter().position(|l| l == difficulty) {
            self.chosen.insert(campaign.to_string(), place);
        }
    }

    /// Notes mission `mission` of `campaign` as selected, which writes its
    /// progress when it's another than the one selected last.
    pub(crate) fn select(&mut self, campaign: &Id, mission: usize) {
        let last = self.selected.insert(campaign.to_string(), mission);
        if last.unwrap_or(0) != mission {
            self.write(campaign);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "campaign_aa_tutorial";

    fn levels() -> Vec<Id> {
        ["easy", "medium", "hard"].map(Id::from).to_vec()
    }

    /// A fresh two-mission campaign at Normal, as the game writes it.
    const FRESH: [u8; 70] = {
        let mut out = [0u8; 70];
        out[4] = 20;
        let id = ID.as_bytes();
        let mut i = 0;
        while i < id.len() {
            out[6 + 2 * i] = id[i];
            i += 1;
        }
        out[46] = 1; // incomplete
        out[62] = 1; // the second mission locked
        out[66] = 1; // Normal
        out
    };

    fn read(bytes: &[u8], missions: usize) -> Option<Reached> {
        Reached::read(bytes, ID, missions, 3, 1)
    }

    #[test]
    fn a_file_reads_and_writes_as_the_game_does() {
        let reached = read(&FRESH, 2).unwrap();
        assert_eq!(reached, Reached::fresh(2, 1));
        assert_eq!(reached.bytes(ID), FRESH);
    }

    #[test]
    fn another_campaigns_or_versions_file_is_refused() {
        assert!(Reached::read(&FRESH, "campaign_aa_axis", 2, 3, 1).is_none());
        assert!(Reached::read(&FRESH, "CAMPAIGN_AA_TUTORIAL", 2, 3, 1).is_some());
        let mut versioned = FRESH;
        versioned[0] = 1;
        assert!(read(&versioned, 2).is_none());
        let mut entry = FRESH;
        entry[50] = 1;
        assert!(read(&entry, 2).is_none());
        assert!(read(&FRESH[..30], 2).is_none());
    }

    #[test]
    fn what_a_short_file_leaves_out_is_open_or_the_default() {
        // No difficulty, then no second mission.
        let reached = read(&FRESH[..66], 2).unwrap();
        assert_eq!(
            (reached.states.as_slice(), reached.difficulty),
            (&[OPEN, LOCKED][..], 1)
        );
        let reached = read(&FRESH[..58], 2).unwrap();
        assert_eq!(reached.states, [OPEN, OPEN]);
    }

    #[test]
    fn a_file_with_more_missions_than_the_campaign_misreads_its_difficulty() {
        let reached = read(&FRESH, 1).unwrap();
        assert_eq!(reached.states, [OPEN]);
        // The second mission's version, 0, taken as the difficulty.
        assert_eq!(reached.difficulty, 0);
    }

    #[test]
    fn a_difficulty_out_of_range_is_the_nearest() {
        let mut high = FRESH;
        high[66] = 7;
        assert_eq!(read(&high, 2).unwrap().difficulty, 2);
        let mut low = FRESH;
        low[66..70].copy_from_slice(&(-1i32).to_le_bytes());
        assert_eq!(read(&low, 2).unwrap().difficulty, 0);
    }

    fn progress(missions: usize) -> (Progress, Id) {
        let mut progress = Progress::beside(None, None, levels(), &Id::from("medium"));
        let id = Id::from(ID);
        progress.need(&id, missions);
        (progress, id)
    }

    #[test]
    fn completing_the_open_mission_opens_the_next_and_the_last_the_campaign() {
        let (mut progress, id) = progress(3);
        progress.completed(&id, 0);
        assert_eq!(
            [0, 1, 2].map(|m| progress.state(&id, m)),
            [COMPLETE, OPEN, LOCKED]
        );
        // Again, or one not reached: nothing changes.
        progress.completed(&id, 0);
        progress.completed(&id, 2);
        assert_eq!(progress.state(&id, 2), LOCKED);
        progress.completed(&id, 1);
        progress.completed(&id, 2);
        assert!(progress.complete(&id));
    }

    #[test]
    fn the_complete_key_completes_every_mission() {
        let (mut progress, id) = progress(16);
        progress.all_completed(&id);
        assert!((0..16).all(|m| progress.state(&id, m) == COMPLETE));
        assert!(progress.complete(&id));
    }

    #[test]
    fn a_difficulty_chosen_is_kept_once_progress_is_written() {
        let dir = std::env::temp_dir().join(format!("campaigns-{}", std::process::id()));
        let options = dir.join("options.toml");
        let id = &Id::from(ID);
        let mut progress = Progress::beside(
            Some(&options),
            Some("CampaignSave"),
            levels(),
            &Id::from("medium"),
        );
        progress.need(id, 2);
        assert_eq!(
            std::fs::read(dir.join("CampaignSave").join(format!("{ID}.rcs"))).unwrap(),
            FRESH
        );
        progress.choose(id, &Id::from("hard"));
        // The first mission is the one selected to start with.
        progress.select(id, 0);
        progress.select(id, 1);
        progress.choose(id, &Id::from("easy"));
        let mut again = Progress::beside(
            Some(&options),
            Some("CampaignSave"),
            levels(),
            &Id::from("medium"),
        );
        again.need(id, 2);
        assert_eq!(again.difficulty(id), Some(Id::from("hard")));
        // Completing a mission, even one complete already, writes it.
        progress.completed(id, 0);
        progress.completed(id, 0);
        let mut again = Progress::beside(
            Some(&options),
            Some("CampaignSave"),
            levels(),
            &Id::from("medium"),
        );
        again.need(id, 2);
        assert_eq!(again.difficulty(id), Some(Id::from("easy")));
        assert_eq!(again.state(id, 0), COMPLETE);
        _ = std::fs::remove_dir_all(dir);
    }
}
