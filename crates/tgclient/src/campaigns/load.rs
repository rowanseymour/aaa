//! The campaign screen's Load: the saves dialog listing the selected
//! campaign's saves, which carries the one chosen on as its mission. Built
//! to the Loading rules of `docs/spec/saved-games.toml`.

use bevy::prelude::*;
use tgdata::{Campaign, Id, MissionKind};
use tgmap::SaveHeader;

use super::{COMPLETE, Campaigns, OPEN, Picked, Progress, Remembered};
use crate::saves::{self, Dialog, LastUsed, Opening, Purpose, tell};
use crate::{Data, Screen};

/// Why a save can't be loaded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Refusal {
    /// A World War II save.
    WrongKind,
    /// It names no campaign there is, or a mission not open in it.
    NotCampaign,
    /// It's of no campaign at all.
    OtherCampaign,
}

/// The campaign and mission the save with `header` carries on, by place,
/// or why it can't be loaded. A save of another campaign than the one
/// picked makes its own the one played ([saved-games#load-campaign-save]).
///
/// [saved-games#load-campaign-save]: ../../../../docs/spec/saved-games.toml
fn check(
    header: &SaveHeader,
    campaigns: &[Campaign],
    progress: &Progress,
) -> Result<(usize, usize), Refusal> {
    if header.world_war() {
        return Err(Refusal::WrongKind);
    }
    let named = Id::from(header.campaign.as_deref().ok_or(Refusal::OtherCampaign)?);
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
    Ok((campaign, mission))
}

/// What the campaign screen's Load says of saves it refuses, from the
/// string tables.
fn refused(refusal: Refusal, shown: &str, strings: &tgdata::Strings) -> String {
    let words = saves::Words::of(strings);
    match refusal {
        Refusal::WrongKind => words.wrong_kind.replacen("%s", shown, 1),
        Refusal::NotCampaign => crate::ui::said(strings)(
            "staging_saved_game_not_campaign_map",
            "Saved Game is not a valid campaign map.",
        ),
        Refusal::OtherCampaign => words.other_campaign(shown),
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
        kind: saves::Kind::Campaign,
        shown: format!("{}/{}", kept.folder, c.id),
        extension: kept.extension.clone(),
        purpose: Purpose::Load(load),
        screen: Screen::Campaign,
        title: String::new(),
    };
    saves::open(world, opening);
}

/// Loads the save selected, or says why not.
pub(crate) fn load(world: &mut World) {
    let Some(dialog) = world.get_resource::<Dialog>() else {
        return;
    };
    let game = world.resource::<Data>().0.clone();
    let strings = game.strings();
    let words = saves::Words::of(&strings);
    let (save, shown) = match dialog.to_load(world, &words) {
        Ok(chosen) => chosen,
        Err(said) => return tell(world, said),
    };
    let kind = dialog.kind;
    let checked = check(
        &save.header,
        &world.resource::<Campaigns>().list,
        world.resource::<Progress>(),
    );
    let (campaign, mission) = match checked {
        Ok(at) => at,
        Err(refusal) => return tell(world, refused(refusal, &shown, &strings)),
    };
    let file = save.file;
    let brief = match tgmap::Brief::load_saved(&game, &file) {
        Ok(brief) => brief,
        Err(e) => {
            error!("{e}");
            return tell(
                world,
                crate::actions::fill(&words.not_loaded, &[&shown, &e]),
            );
        }
    };
    world.resource_mut::<LastUsed>().used(kind, file.clone());
    saves::close(world);
    let c = world.resource::<Campaigns>().list[campaign].clone();
    world.resource_mut::<Remembered>().last = Some(c.id.to_string());
    *world.resource_mut::<Picked>() = Picked {
        campaign,
        mission: Some(mission),
    };
    // The person goes back to the side they played, the computer
    // players to the rest.
    let person = crate::lobby::saved_person(&brief, &world.resource::<crate::Nickname>().0);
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
            rules: Vec::new(),
            sides: Vec::new(),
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
        let check = |h: &SaveHeader| check(h, &campaigns, &progress);
        assert_eq!(check(&header(Some("ALLIES"), Some(1), 6)), Ok((0, 1)));
        // Not yet open.
        let locked = header(Some("allies"), Some(2), 6);
        assert_eq!(check(&locked), Err(Refusal::NotCampaign));
        // A video, a mission there isn't, or a campaign there isn't.
        for refused in [
            header(Some("allies"), Some(0), 6),
            header(Some("allies"), Some(9), 6),
            header(Some("allies"), None, 6),
            header(Some("pacific"), Some(1), 6),
        ] {
            assert_eq!(check(&refused), Err(Refusal::NotCampaign));
        }
        assert_eq!(check(&header(None, None, 5)), Err(Refusal::WrongKind));
        // A skirmish's save.
        assert_eq!(check(&header(None, None, 2)), Err(Refusal::OtherCampaign));
    }

    #[test]
    fn a_save_of_another_open_campaign_carries_on_in_that_campaign() {
        let campaigns = campaigns();
        let levels = vec![Id::from("medium")];
        let mut progress = Progress::beside(None, None, levels, &Id::from("medium"));
        for c in &campaigns {
            progress.need(&c.id, c.missions.len());
        }
        progress.completed(&campaigns[1].id, 0);
        let other = header(Some("axis"), Some(1), 6);
        assert_eq!(check(&other, &campaigns, &progress), Ok((1, 1)));
    }

    #[test]
    fn a_save_of_no_campaign_is_refused_with_its_path() {
        let said = refused(
            Refusal::OtherCampaign,
            "CampaignSave/allies/skirm.RCG",
            &tgdata::Strings::default(),
        );
        assert_eq!(
            said,
            "Error loading 'CampaignSave/allies/skirm.RCG': \
             Attempted to load a saved game that was for a different campaign"
        );
    }
}
