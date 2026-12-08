//! The campaign screen's Load: the saves dialog listing the selected
//! campaign's saves, which carries the one chosen on as its mission. Built
//! to the Loading rules of `docs/spec/saved-games.toml`.

use bevy::prelude::*;
use tgdata::{Campaign, Id, MissionKind};
use tgmap::SaveHeader;

use super::{COMPLETE, Campaigns, OPEN, Picked, Progress, Remembered};
use crate::fields::Field;
use crate::saves::{self, Dialog, LastUsed, Opening, Purpose, tell};
use crate::{Data, Screen};

/// Why a save can't be loaded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Refusal {
    /// None's chosen, or its header can't be read.
    Missing,
    /// A World War II save.
    WrongKind,
    /// It names no campaign there is, or a mission not open in it.
    NotCampaign,
    /// It's of a campaign other than the one it's loaded from.
    OtherCampaign,
}

/// The campaign and mission the save with `header` carries on, by place,
/// or why it can't be loaded from the screen of campaign `from`.
fn check(
    header: Option<&SaveHeader>,
    campaigns: &[Campaign],
    progress: &Progress,
    from: usize,
) -> Result<(usize, usize), Refusal> {
    let header = header.ok_or(Refusal::Missing)?;
    if header.world_war() {
        return Err(Refusal::WrongKind);
    }
    let named = Id::from(header.campaign.as_deref().ok_or(Refusal::NotCampaign)?);
    let campaign = (campaigns.iter())
        .position(|c| c.id == named)
        .ok_or(Refusal::NotCampaign)?;
    let c = &campaigns[campaign];
    let a_map = |m: &usize| {
        let kind = c.missions.get(*m).map(|m| &m.kind);
        kind.is_some_and(|k| !matches!(k, MissionKind::Cinematic(_)))
    };
    let mission = header.mission.filter(a_map).ok_or(Refusal::NotCampaign)?;
    if !matches!(progress.state(&c.id, mission), OPEN | COMPLETE) {
        return Err(Refusal::NotCampaign);
    }
    if campaign != from {
        return Err(Refusal::OtherCampaign);
    }
    Ok((campaign, mission))
}

/// What the campaign screen's Load says of saves it refuses, from the
/// string tables.
struct Words {
    not_campaign: String,
    other_campaign: String,
}

impl Words {
    fn of(strings: &tgdata::Strings) -> Words {
        let said = crate::ui::said(strings);
        Words {
            not_campaign: said(
                "staging_saved_game_not_campaign_map",
                "Saved Game is not a valid campaign map.",
            ),
            other_campaign: said(
                "failed_to_load_campaign_map",
                "Attempted to load a saved game that was for a different campaign",
            ),
        }
    }

    /// What's said of `refusal` of the file shown as `path`.
    fn refused(&self, refusal: Refusal, path: &str, shared: &saves::Words) -> String {
        match refusal {
            Refusal::Missing => shared.missing.replacen("%s", path, 1),
            Refusal::WrongKind => shared.wrong_kind.replacen("%s", path, 1),
            Refusal::NotCampaign => self.not_campaign.clone(),
            Refusal::OtherCampaign => self.other_campaign.clone(),
        }
    }
}

/// Opens the dialog on the saves of the campaign picked.
pub(super) fn open(world: &mut World) {
    let campaigns = world.resource::<Campaigns>();
    let picked = world.resource::<Picked>().campaign;
    let (Some(c), Some(kept)) = (campaigns.list.get(picked), &campaigns.folder) else {
        return;
    };
    let Some(folder) = world.resource::<Progress>().saves(c.id.as_str()) else {
        return;
    };
    let opening = Opening {
        folder,
        shown: format!("{}/{}", kept.folder, c.id),
        extension: kept.extension.clone(),
        purpose: Purpose::Load(load),
        screen: Screen::Campaign,
        title: String::new(),
    };
    saves::open(world, opening);
}

/// Loads the save the box names, or says why not.
pub(crate) fn load(world: &mut World) {
    let Some(dialog) = world.get_resource::<Dialog>() else {
        return;
    };
    let typed = world
        .get::<Field>(dialog.field)
        .map_or("", |f| f.text.as_str());
    let (file, shown) = dialog.chosen(typed.trim());
    let header = match dialog.selection() {
        Some(save) => Some(save.header.clone()),
        None => SaveHeader::read(&file).ok(),
    };
    let folder = dialog.folder.clone();
    let game = world.resource::<Data>().0.clone();
    let words = Words::of(&game.strings());
    let shared = saves::Words::of(&game.strings());
    let from = world.resource::<Picked>().campaign;
    let checked = check(
        header.as_ref(),
        &world.resource::<Campaigns>().list,
        world.resource::<Progress>(),
        from,
    );
    let (campaign, mission) = match checked {
        Ok(at) => at,
        Err(refusal) => return tell(world, words.refused(refusal, &shown, &shared)),
    };
    let brief = match tgmap::Brief::load_saved(&game, &file) {
        Ok(brief) => brief,
        Err(e) => {
            error!("{e}");
            let said = shared.not_loaded.replacen("%s", &shown, 1);
            return tell(world, said.replacen("%s", &e, 1));
        }
    };
    world
        .resource_mut::<LastUsed>()
        .0
        .insert(folder, file.clone());
    saves::close(world);
    let c = world.resource::<Campaigns>().list[campaign].clone();
    world.resource_mut::<Remembered>().last = Some(c.id.to_string());
    *world.resource_mut::<Picked>() = Picked {
        campaign,
        mission: Some(mission),
    };
    // Who plays which side is as a new match's launch gives them out.
    let person = crate::lobby::default_person(&brief.players, crate::Side(None));
    let setup = tghost::Setup {
        map: file.display().to_string(),
        saved: Some(file),
        seed: world.resource::<crate::Seed>().get(),
        computers: crate::lobby::computer_sides(&brief.players, person),
        ..Default::default()
    };
    super::launch(world, campaign, mission, brief, person, setup);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(campaign: Option<&str>, mission: Option<usize>, kind: u32) -> SaveHeader {
        SaveHeader {
            title: "Battle of El Alamein".into(),
            map: "Maps/Campaign/allies01_el_alamein.RMP".into(),
            kind,
            campaign: campaign.map(str::to_string),
            mission,
            saved: None,
        }
    }

    fn campaigns() -> Vec<Campaign> {
        let mission = |kind| tgdata::Mission {
            name: String::new(),
            kind,
            loading_pictures: None,
            success: String::new(),
            failure: String::new(),
            last: false,
        };
        let campaign = |id: &str| Campaign {
            id: Id::from(id),
            name: String::new(),
            depends_on: None,
            complete_picture: None,
            incomplete_picture: None,
            complete_colour: [0.0; 3],
            incomplete_colour: [1.0; 3],
            missions: vec![
                mission(MissionKind::Cinematic("opening".into())),
                mission(MissionKind::Playable("one".into())),
                mission(MissionKind::Playable("two".into())),
            ],
        };
        vec![campaign("allies"), campaign("axis")]
    }

    #[test]
    fn a_save_loads_only_into_a_mission_that_is_open() {
        let campaigns = campaigns();
        let levels = vec![Id::from("medium")];
        let mut progress = Progress::beside(None, None, levels, &Id::from("medium"));
        for c in &campaigns {
            progress.need(&c.id, c.missions.len());
        }
        progress.completed(&campaigns[0].id, 0);
        let check = |h: Option<&SaveHeader>| check(h, &campaigns, &progress, 0);
        assert_eq!(check(None), Err(Refusal::Missing));
        assert_eq!(check(Some(&header(Some("ALLIES"), Some(1), 6))), Ok((0, 1)));
        // Not yet open.
        let locked = header(Some("allies"), Some(2), 6);
        assert_eq!(check(Some(&locked)), Err(Refusal::NotCampaign));
        // A video, a mission there isn't, no campaign or one there isn't.
        for refused in [
            header(Some("allies"), Some(0), 6),
            header(Some("allies"), Some(9), 6),
            header(Some("allies"), None, 6),
            header(None, None, 2),
            header(Some("pacific"), Some(1), 6),
        ] {
            assert_eq!(check(Some(&refused)), Err(Refusal::NotCampaign));
        }
        assert_eq!(check(Some(&header(None, None, 5))), Err(Refusal::WrongKind));
        progress.completed(&campaigns[1].id, 0);
        let other = header(Some("axis"), Some(1), 6);
        assert_eq!(
            super::check(Some(&other), &campaigns, &progress, 0),
            Err(Refusal::OtherCampaign)
        );
    }
}
