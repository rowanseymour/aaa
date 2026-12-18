//! The campaigns: the screen that picks a campaign, a mission and a
//! difficulty, playing missions one after another with no lobby, and the
//! progress kept between runs. `docs/spec/campaigns.toml` is what it's built to.
//!
//! Progress is kept in the original's files, in this project's own
//! folder beside the options file.

mod load;
mod progress;

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use tgdata::{Campaign, Id, MissionKind};

use crate::keys::Chord;
use crate::loading::Pending;
use crate::options::Options;
use crate::ui::{
    Dropdown, Font, Ink, SpawnButton, Surface, called, coloured, label, panel, toggle,
};
use crate::{Data, Screen, Seed, confirm, menu};
pub(crate) use load::load as load_save;
pub(crate) use progress::COMPLETE;
pub(crate) use progress::Progress;
use progress::{LOCKED, OPEN};

/// The world rule a campaign's difficulty sets.
pub(crate) const DIFFICULTY: &str = tgdata::DIFFICULTY_LEVEL;

pub struct CampaignsPlugin;

impl Plugin for CampaignsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Picked>()
            .init_resource::<DifficultyOpen>()
            .init_resource::<Backdrop>()
            .init_resource::<Remembered>()
            .add_systems(OnEnter(Screen::MainMenu), |mut commands: Commands| {
                commands.remove_resource::<Playing>()
            })
            .add_systems(
                OnEnter(Screen::Campaign),
                (arrive, play_backdrop, bind_complete),
            )
            .add_systems(
                Update,
                (
                    complete_by_key.run_if(not(resource_exists::<crate::saves::Dialog>)),
                    close_difficulty,
                    spawn.run_if(
                        resource_changed::<Picked>
                            .or_else(resource_changed::<Progress>)
                            .or_else(resource_changed::<DifficultyOpen>),
                    ),
                )
                    .chain()
                    .run_if(in_state(Screen::Campaign)),
            );
    }
}

/// The campaigns, in the order the screen lists them, and the
/// difficulties they can be played at.
#[derive(Resource)]
pub(crate) struct Campaigns {
    pub(crate) list: Vec<Campaign>,
    /// Each difficulty's id and name, easiest first.
    pub(crate) difficulties: Vec<(Id, String)>,
    /// What a campaign starts at.
    pub(crate) default: Id,
    /// Where progress and saves are kept in the user folder.
    pub(crate) folder: Option<tgdata::CampaignFolder>,
}

impl Campaigns {
    pub(crate) fn of(game: &tgdata::GameData) -> Self {
        let rule = game.lobby_rules().into_iter().find(|r| r.id == DIFFICULTY);
        let difficulties = match rule.as_ref().map(|r| &r.kind) {
            Some(tgdata::RuleKind::Choice(choices)) => (choices.iter())
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect(),
            _ => Vec::new(),
        };
        // Spelt as the choice is.
        let default = Id::from(rule.map_or(String::new(), |r| r.default));
        let default = (difficulties.iter())
            .find(|(id, _)| *id == default)
            .map_or(default, |(id, _)| id.clone());
        Campaigns {
            list: game.campaigns(),
            difficulties,
            default,
            folder: game.campaign_folder(),
        }
    }
}

/// What the campaign screen remembers between runs, kept with the
/// options.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub(crate) struct Remembered {
    /// The campaign last chosen, by id.
    pub(crate) last: Option<String>,
    /// Whether the screen has stopped suggesting a campaign be finished
    /// before the one after it.
    pub(crate) dependencies_waived: bool,
}

impl Remembered {
    pub(crate) fn kept(&self) -> crate::saved::CampaignsKept {
        crate::saved::CampaignsKept {
            last: self.last.clone(),
            dependencies_waived: Some(self.dependencies_waived),
        }
    }

    pub(crate) fn take(&mut self, kept: &crate::saved::CampaignsKept) {
        self.last.clone_from(&kept.last);
        self.dependencies_waived = kept.dependencies_waived.unwrap_or(false);
    }
}

/// What the campaign screen has picked.
#[derive(Resource, Default, Clone, Debug)]
pub(crate) struct Picked {
    pub(crate) campaign: usize,
    /// None where every mission is complete and none's been picked.
    mission: Option<usize>,
}

/// The campaign mission being played, from launching it until the menus.
#[derive(Resource, Clone, Debug)]
pub(crate) struct Playing {
    pub(crate) campaign: usize,
    pub(crate) mission: usize,
}

/// The missions of `campaign` the screen lists, by place: all but those
/// locked.
fn listed(progress: &Progress, campaign: &Campaign) -> Vec<usize> {
    let missions = 0..campaign.missions.len();
    missions
        .filter(|&m| progress.state(&campaign.id, m) != LOCKED)
        .collect()
}

/// The mission picked on arriving at a campaign: the first open, if any.
fn open(progress: &Progress, campaign: &Campaign) -> Option<usize> {
    (0..campaign.missions.len()).find(|&m| progress.state(&campaign.id, m) == OPEN)
}

/// Reads every campaign's progress, and picks the campaign last chosen,
/// its open mission and its difficulty.
fn arrive(
    mut commands: Commands,
    mut picked: ResMut<Picked>,
    campaigns: Res<Campaigns>,
    mut progress: ResMut<Progress>,
    remembered: Res<Remembered>,
    mut open: ResMut<DifficultyOpen>,
) {
    open.set_if_neq(DifficultyOpen(false));
    // Kept while what's on the screen is laid out again.
    commands.spawn((Camera2d, DespawnOnExit(Screen::Campaign)));
    for c in &campaigns.list {
        progress.need(&c.id, c.missions.len());
    }
    let last = remembered.last.as_deref().map(Id::from);
    let at = |id: &Id| campaigns.list.iter().position(|c| &c.id == id);
    let campaign = last.as_ref().and_then(at).unwrap_or(0);
    *picked = pick(&campaigns, &progress, campaign);
}

/// Plays the menus' background videos for the mission list to stand
/// over, from one picked at random, for as long as the screen's up.
fn play_backdrop(mut commands: Commands, data: Res<Data>, mut images: ResMut<Assets<Image>>) {
    let videos = backdrops(&data.0);
    let backdrop = (!videos.is_empty()).then(|| {
        let first = (crate::random::Random::of_launch().next() * videos.len() as f32) as usize;
        let videos = crate::video::Looping::new(videos, first, &mut images);
        let image = videos.image.clone();
        commands.spawn((videos, DespawnOnExit(Screen::Campaign)));
        image
    });
    commands.insert_resource(Backdrop(backdrop));
}

fn pick(campaigns: &Campaigns, progress: &Progress, campaign: usize) -> Picked {
    let Some(c) = campaigns.list.get(campaign) else {
        return Picked::default();
    };
    Picked {
        campaign,
        mission: open(progress, c),
    }
}

/// Everything on the screen, which is laid out again as the campaign
/// picked or its progress changes.
#[derive(Component)]
struct CampaignScreen;

#[derive(Component)]
struct CampaignChoice(usize);

#[derive(Component)]
struct MissionChoice(usize);

#[derive(Component)]
struct DifficultyChoice(Id);

/// The picture the videos the mission list stands over are drawn into,
/// played from arriving at the screen.
#[derive(Resource, Default)]
struct Backdrop(Option<Handle<Image>>);

/// Where the menus' background videos are listed.
const BACKDROP_FILE: &str = "UI/Menus/menu_background.tgi";
const BACKDROP_PANEL: &str = "MenuBackground";
const BACKDROP_VIDEOS: &str = "IntroCinematic";

/// The menus' background videos, as the data lists them.
fn backdrops(game: &tgdata::GameData) -> Vec<String> {
    (game.screen_widget(BACKDROP_FILE, BACKDROP_PANEL))
        .and_then(|w| w.find(BACKDROP_VIDEOS).map(|v| v.videos.clone()))
        .unwrap_or_default()
}

/// Whether the list of difficulties is open.
#[derive(Resource, Default, PartialEq)]
struct DifficultyOpen(bool);

/// Part of the list of difficulties, which a click anywhere else closes.
#[derive(Component)]
struct InList;

/// How wide the difficulty's list is.
const DIFFICULTY_WIDTH: f32 = 200.0;

#[allow(clippy::too_many_arguments)]
fn spawn(
    mut commands: Commands,
    campaigns: Res<Campaigns>,
    progress: Res<Progress>,
    picked: Res<Picked>,
    open: Res<DifficultyOpen>,
    backdrop: Res<Backdrop>,
    data: Res<Data>,
    shown: Query<Entity, With<CampaignScreen>>,
    mut images: ResMut<Assets<Image>>,
    formats: Res<CompressedImageFormatSupport>,
) {
    shown.iter().for_each(|e| commands.entity(e).despawn());
    let game = &data.0;
    let strings = game.strings();
    let said = crate::ui::said(&strings);
    let root = commands
        .spawn((
            DespawnOnExit(Screen::Campaign),
            CampaignScreen,
            Node {
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(16)),
                column_gap: px(16),
                ..default()
            },
        ))
        .id();
    let column = |commands: &mut Commands, width: Option<f32>| {
        let node = Node {
            width: width.map_or(auto(), px),
            flex_grow: if width.is_some() { 0.0 } else { 1.0 },
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(8),
            ..default()
        };
        commands
            .spawn((ChildOf(root), panel(Surface::Panel, node)))
            .id()
    };

    let left = column(&mut commands, Some(320.0));
    for (i, c) in campaigns.list.iter().enumerate() {
        let picture = if progress.complete(&c.id) {
            &c.complete_picture
        } else {
            &c.incomplete_picture
        };
        let image = picture
            .as_deref()
            .and_then(|p| crate::ui::read_image(game, p, formats.0));
        let entry = commands
            .spawn((
                toggle(c.name.clone(), Font::Large),
                called(format!("campaign.{}", c.id)),
                CampaignChoice(i),
                ChildOf(left),
            ))
            .insert(crate::ui::Chosen(i == picked.campaign))
            .observe(choose_campaign)
            .id();
        if let Some(image) = image {
            // A clear picture still sets the button's height, so it matches
            // the others, but takes no width, so the name stays centred.
            let shown = !crate::ui::clear(&image);
            let picture = commands
                .spawn(Node {
                    width: px(if shown { 48 } else { 0 }),
                    height: px(48),
                    margin: UiRect::right(px(if shown { 8 } else { 0 })),
                    ..default()
                })
                .id();
            if shown {
                commands
                    .entity(picture)
                    .insert(ImageNode::new(images.add(image)));
            }
            commands
                .entity(entry)
                .insert_children(0, &[picture])
                .insert(crate::ui::card(crate::ui::padded()));
        }
    }

    let middle = column(&mut commands, None);
    let well = commands
        .spawn((
            ChildOf(middle),
            crate::ui::well(Node {
                flex_grow: 1.0,
                overflow: Overflow::clip(),
                ..default()
            }),
        ))
        .id();
    if let Some(video) = &backdrop.0 {
        // Covering the list's whole box at its own shape, cut to it, and
        // darkened for the names over it to be read.
        let cover = Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..default()
        };
        let picture = Node {
            min_width: percent(100),
            min_height: percent(100),
            flex_shrink: 0.0,
            ..default()
        };
        let image = ImageNode::new(video.clone());
        let dim = Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        };
        commands.spawn((
            ChildOf(well),
            cover,
            Pickable::IGNORE,
            children![
                (picture, image, crate::video::Shaped, Pickable::IGNORE),
                (dim, Surface::Scrim, Pickable::IGNORE)
            ],
        ));
    }
    let list = commands
        .spawn((
            ChildOf(well),
            Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(4)),
                row_gap: px(2),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ScrollPosition::default(),
        ))
        .id();
    if let Some(c) = campaigns.list.get(picked.campaign) {
        let [done, undone] = [c.complete_colour, c.incomplete_colour].map(Color::srgb_from_array);
        for i in listed(&progress, c) {
            let m = &c.missions[i];
            let colour = match progress.state(&c.id, i) {
                COMPLETE => done,
                _ => undone,
            };
            let node = Node {
                padding: UiRect::axes(px(8), px(4)),
                flex_shrink: 0.0,
                ..default()
            };
            commands
                .spawn((
                    crate::ui::list_item(node),
                    called(mission_name(m)),
                    MissionChoice(i),
                    ChildOf(list),
                    children![coloured(m.name.clone(), Font::Body, colour)],
                ))
                .insert(crate::ui::Chosen(picked.mission == Some(i)))
                .observe(choose_mission);
        }
    }
    // The label beside the list, at the right, as the original has it.
    let row = commands
        .spawn((
            ChildOf(middle),
            Node {
                justify_content: JustifyContent::End,
                align_items: AlignItems::Center,
                column_gap: px(12),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        label(
            said("choose_campaign_Child_text", "Difficulty"),
            Font::Body,
            Ink::Body,
        ),
        ChildOf(row),
    ));
    let difficulty = (campaigns.list.get(picked.campaign))
        .and_then(|c| progress.difficulty(&c.id))
        .unwrap_or(campaigns.default.clone());
    let name = (campaigns.difficulties.iter())
        .find(|(id, _)| *id == difficulty)
        .map_or(String::new(), |(_, name)| name.clone());
    let dropdown = Dropdown {
        id: "difficulty".into(),
        row,
        width: px(DIFFICULTY_WIDTH),
        label: name.into(),
        open: open.0,
    };
    let choices = (campaigns.difficulties.iter()).map(|(id, name)| {
        (
            id.to_string(),
            (DifficultyChoice(id.clone()), InList),
            name.clone(),
        )
    });
    let list = dropdown.spawn(
        &mut commands,
        InList,
        |_: On<Activate>, mut open: ResMut<DifficultyOpen>| open.0 = !open.0,
        choices,
        choose_difficulty,
    );
    // It's at the foot of the screen.
    if let Some(list) = list {
        crate::ui::rise(&mut commands, list);
    }

    let right = commands
        .spawn((
            ChildOf(root),
            Node {
                width: px(240),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::End,
                row_gap: px(12),
                ..default()
            },
        ))
        .id();
    if picked.mission.is_some() {
        commands.spawn_button(
            right,
            said("choose_campaign_Client_View_text", "Play"),
            Font::Large,
            "campaign.play",
            ask_play,
        );
    }
    if campaigns.folder.is_some() {
        commands.spawn_button(
            right,
            said("choose_campaign_Client_View_text_3", "Load"),
            Font::Large,
            "campaign.load",
            |_: On<Activate>, mut commands: Commands| commands.run_system_cached(load::open),
        );
    }
    commands.spawn_button(
        right,
        said("choose_campaign_Client_View_text_4", "Back"),
        Font::Large,
        "campaign.back",
        menu::open(menu::MenuPage::NewGame),
    );
}

fn choose_campaign(
    activate: On<Activate>,
    choices: Query<&CampaignChoice>,
    campaigns: Res<Campaigns>,
    progress: Res<Progress>,
    mut picked: ResMut<Picked>,
    mut remembered: ResMut<Remembered>,
) {
    if let Ok(CampaignChoice(i)) = choices.get(activate.entity) {
        *picked = pick(&campaigns, &progress, *i);
        remembered.last = campaigns.list.get(*i).map(|c| c.id.to_string());
    }
}

/// Picks a mission, marking it chosen where it's listed rather than
/// laying the screen out again, which would draw the screen's buttons
/// unhovered for a frame. Only the first mission picked adds Play.
fn choose_mission(
    activate: On<Activate>,
    mut choices: Query<(Entity, &MissionChoice, &mut crate::ui::Chosen)>,
    campaigns: Res<Campaigns>,
    mut progress: ResMut<Progress>,
    mut picked: ResMut<Picked>,
) {
    let Ok((_, &MissionChoice(i), _)) = choices.get(activate.entity) else {
        return;
    };
    if picked.mission.is_none() {
        picked.mission = Some(i);
    } else {
        picked.bypass_change_detection().mission = Some(i);
    }
    if let Some(c) = campaigns.list.get(picked.campaign) {
        // Where the screen opens next time, which nothing on it shows.
        progress.bypass_change_detection().select(&c.id, i);
    }
    for (entity, _, mut chosen) in &mut choices {
        chosen.set_if_neq(crate::ui::Chosen(entity == activate.entity));
    }
}

fn choose_difficulty(
    activate: On<Activate>,
    choices: Query<&DifficultyChoice>,
    campaigns: Res<Campaigns>,
    mut progress: ResMut<Progress>,
    picked: Res<Picked>,
    mut open: ResMut<DifficultyOpen>,
) {
    open.0 = false;
    if let (Ok(DifficultyChoice(id)), Some(c)) = (
        choices.get(activate.entity),
        campaigns.list.get(picked.campaign),
    ) {
        progress.choose(&c.id, id);
    }
}

/// Closes the list of difficulties on a click anywhere but on it.
fn close_difficulty(
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    mut open: ResMut<DifficultyOpen>,
    list: Query<&bevy::picking::hover::Hovered, With<InList>>,
) {
    let pressed = mouse.is_some_and(|m| m.just_pressed(MouseButton::Left));
    if pressed && !list.iter().any(|h| h.get()) {
        open.set_if_neq(DifficultyOpen(false));
    }
}

/// The keys that complete the campaign picked, which the hotkey files
/// bind on the campaign screen.
#[derive(Resource, Default)]
struct CompleteKeys(Vec<Chord>);

/// What the hotkey files call the campaign screen, and completing a
/// campaign on it.
const SCREEN: &str = "ChooseCampaign";
const COMPLETE_ACTION: &str = "CampaignComplete";

fn bind_complete(mut commands: Commands, data: Res<Data>, options: Res<Options>) {
    let hotkeys = data.0.hotkeys(options.hotkeys());
    commands.insert_resource(CompleteKeys(complete_chords(&hotkeys)));
}

/// The keys among `hotkeys` that complete a campaign on its screen.
fn complete_chords(hotkeys: &[tgdata::Hotkey]) -> Vec<Chord> {
    let on_screen = |h: &&tgdata::Hotkey| {
        let place = h.target.split('|').next().unwrap_or_default();
        place.eq_ignore_ascii_case(SCREEN) && h.action() == COMPLETE_ACTION
    };
    let chords = hotkeys.iter().filter(on_screen);
    chords.filter_map(|h| Chord::parse(&h.chord)).collect()
}

/// Marks every mission of the campaign picked complete, when its key is
/// pressed.
fn complete_by_key(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<CompleteKeys>,
    campaigns: Res<Campaigns>,
    picked: Res<Picked>,
    mut progress: ResMut<Progress>,
) {
    if !bound.0.iter().any(|chord| chord.pressed(&keys)) {
        return;
    }
    if let Some(c) = campaigns.list.get(picked.campaign) {
        progress.all_completed(&c.id);
    }
}

/// Plays the picked mission, first suggesting the campaign before it be
/// finished, unless that's been waved.
#[allow(clippy::too_many_arguments)]
fn ask_play(
    _: On<Activate>,
    mut commands: Commands,
    campaigns: Res<Campaigns>,
    progress: Res<Progress>,
    remembered: Res<Remembered>,
    picked: Res<Picked>,
    data: Res<Data>,
    words: Res<confirm::Words>,
) {
    let Some(c) = campaigns.list.get(picked.campaign) else {
        return;
    };
    let before = c
        .depends_on
        .as_ref()
        .and_then(|d| campaigns.list.iter().find(|b| &b.id == d));
    let unfinished = before.filter(|b| !progress.complete(&b.id));
    match unfinished {
        Some(before) if !remembered.dependencies_waived => {
            let strings = data.0.strings();
            let question = crate::actions::fill(
                &crate::ui::said(&strings)(
                    "campaign_dependent_campaign_confirm|ss",
                    "Playing the %s is recommended before playing %s. Do you wish to continue?",
                ),
                &[&before.name, &c.name],
            );
            let yes =
                |_: On<Activate>, mut commands: Commands, mut remembered: ResMut<Remembered>| {
                    remembered.dependencies_waived = true;
                    commands.queue(play_picked);
                };
            confirm::confirm(&mut commands, &words, Screen::Campaign, question, yes);
        }
        _ => commands.queue(play_picked),
    }
}

fn play_picked(world: &mut World) {
    let picked = world.resource::<Picked>().clone();
    let Some(mission) = picked.mission else {
        return;
    };
    let campaigns = world.resource::<Campaigns>();
    let Some(c) = campaigns.list.get(picked.campaign) else {
        return;
    };
    let id = c.id.to_string();
    // One in a state the files don't define can't be played.
    let replay = match world.resource::<Progress>().state(&c.id, mission) {
        OPEN => false,
        COMPLETE => true,
        _ => return,
    };
    world.resource_mut::<Remembered>().last = Some(id);
    play(world, picked.campaign, mission, replay);
}

/// Plays mission `mission` of campaign `campaign`. A video counts as
/// watched once it ends; then, unless `replay`ed, the mission after it is
/// played, or else it's back to the campaign screen.
pub(crate) fn play(world: &mut World, campaign: usize, mission: usize, replay: bool) {
    let campaigns = world.resource::<Campaigns>();
    let Some(c) = campaigns.list.get(campaign).cloned() else {
        return;
    };
    let default = campaigns.default.clone();
    let mut progress = world.resource_mut::<Progress>();
    progress.need(&c.id, c.missions.len());
    let difficulty = progress.difficulty(&c.id).unwrap_or(default);
    let at = mission;
    let Some(m) = c.missions.get(at) else {
        world
            .resource_mut::<NextState<Screen>>()
            .set_if_different(Screen::Campaign);
        return;
    };
    world.resource_mut::<Progress>().select(&c.id, at);
    let map = match &m.kind {
        MissionKind::Cinematic(video) => {
            let id = c.id.clone();
            crate::video::play(world, video, false, move |world| {
                world.resource_mut::<Progress>().completed(&id, at);
                match replay {
                    true => world
                        .resource_mut::<NextState<Screen>>()
                        .set_if_different(Screen::Campaign),
                    false => play(world, campaign, at + 1, false),
                }
            });
            return;
        }
        MissionKind::Playable(map) | MissionKind::Cutscene(map) => map,
    };
    let game = world.resource::<Data>().0.clone();
    let Some(found) = game.find_map(map) else {
        error!("{}: no such map", map);
        world
            .resource_mut::<NextState<Screen>>()
            .set_if_different(Screen::Campaign);
        return;
    };
    let brief = match tgmap::Brief::load(&game, &found) {
        Ok(brief) => brief,
        Err(e) => {
            error!("{e}");
            world
                .resource_mut::<NextState<Screen>>()
                .set_if_different(Screen::Campaign);
            return;
        }
    };
    let person = brief
        .local
        .or_else(|| crate::lobby::default_person(&brief.players, crate::Side(None)));
    let seed = world.resource::<Seed>().get();
    let setup = tghost::Setup {
        map: found,
        seed,
        computers: crate::lobby::computer_sides(&brief.players, person),
        rules: [(Id::from(DIFFICULTY), difficulty.to_string())]
            .into_iter()
            .collect(),
        ..Default::default()
    };
    launch(world, campaign, at, brief, person, setup);
}

/// Loads mission `mission` of campaign `campaign` from `setup`, through
/// the loading screen, to be played by `person`.
fn launch(
    world: &mut World,
    campaign: usize,
    mission: usize,
    brief: tgmap::Brief,
    person: Option<u32>,
    setup: tghost::Setup,
) {
    let campaigns = world.resource::<Campaigns>();
    let pictures = (campaigns.list.get(campaign))
        .and_then(|c| c.missions.get(mission))
        .and_then(|m| m.loading_pictures.clone());
    if let Some(c) = campaigns.list.get(campaign).map(|c| c.id.clone()) {
        world.resource_mut::<Progress>().select(&c, mission);
    }
    world.insert_resource(Pending {
        title: brief.name,
        description: brief.description,
        pictures,
        person,
        from_menu: true,
        mission: true,
        back: Some(Screen::Campaign),
        joined: None,
        setup,
    });
    world.insert_resource(Playing { campaign, mission });
    world
        .resource_mut::<NextState<Screen>>()
        .set(Screen::Loading);
}

/// What scripts call a mission's entry: by the map it's played on, or
/// the video it shows, as the data names the file.
fn mission_name(mission: &tgdata::Mission) -> String {
    let (tgdata::MissionKind::Playable(path)
    | tgdata::MissionKind::Cutscene(path)
    | tgdata::MissionKind::Cinematic(path)) = &mission.kind;
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    format!("mission.{}", crate::ui::slug(stem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mission_is_named_by_its_map_or_video() {
        let mission = |kind| tgdata::Mission {
            name: "El Alamein".into(),
            kind,
            loading_pictures: None,
            success: String::new(),
            failure: String::new(),
            last: false,
        };
        let map = tgdata::MissionKind::Playable("Maps/Campaign/allies01_el_alamein.rmp".into());
        assert_eq!(mission_name(&mission(map)), "mission.allies01-el-alamein");
        let video = tgdata::MissionKind::Cinematic("Movies\\Intro.bik".into());
        assert_eq!(mission_name(&mission(video)), "mission.intro");
    }

    fn campaign(missions: usize) -> Campaign {
        let mission = tgdata::Mission {
            name: String::new(),
            kind: MissionKind::Cinematic(String::new()),
            loading_pictures: None,
            success: String::new(),
            failure: String::new(),
            last: false,
        };
        Campaign {
            id: Id::from("allies"),
            name: String::new(),
            depends_on: None,
            complete_picture: None,
            incomplete_picture: None,
            complete_colour: [0.0; 3],
            incomplete_colour: [1.0; 3],
            missions: vec![mission; missions],
        }
    }

    #[test]
    fn the_missions_listed_are_those_not_locked_and_the_first_open_is_picked() {
        let c = campaign(4);
        let levels = vec![Id::from("medium")];
        let mut progress = Progress::beside(None, None, levels, &Id::from("medium"));
        progress.need(&c.id, 4);
        assert_eq!(
            (listed(&progress, &c), open(&progress, &c)),
            (vec![0], Some(0))
        );
        progress.completed(&c.id, 0);
        assert_eq!(
            (listed(&progress, &c), open(&progress, &c)),
            (vec![0, 1], Some(1))
        );
        progress.all_completed(&c.id);
        assert_eq!(
            (listed(&progress, &c), open(&progress, &c)),
            (vec![0, 1, 2, 3], None)
        );
    }

    #[test]
    fn the_complete_key_is_the_one_the_hotkey_files_bind() {
        let hotkey = |chord: &str, target: &str, command: &str| tgdata::Hotkey {
            chord: chord.to_string(),
            target: target.to_string(),
            command: Some(command.to_string()),
        };
        let hotkeys = [
            hotkey("alt-shift-a", "ChooseCampaign", "CampaignComplete"),
            hotkey("a", "game", "ActorCommand attack"),
        ];
        let chords = complete_chords(&hotkeys);
        assert_eq!(chords.len(), 1);
        assert!(chords[0].alt && chords[0].shift && !chords[0].ctrl);
        assert_eq!(chords[0].key, KeyCode::KeyA);
    }
}
