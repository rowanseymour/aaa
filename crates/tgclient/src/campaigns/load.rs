//! The campaign screen's Load: a dialog listing the selected campaign's
//! saves, which carries the one chosen on as its mission. Built to the
//! Loading rules of `docs/spec/saved-games.toml`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use tgdata::{Campaign, Id, MissionKind};
use tgmap::SaveHeader;

use super::{COMPLETE, Campaigns, OPEN, Picked, Progress, Remembered};
use crate::fields::{Entered, Field, Focused, field};
use crate::ui::{self, Font, Ink, SpawnButton, called, label, layer};
use crate::{Data, Screen, confirm};

/// The most characters the name box takes.
const LONGEST: usize = 64;

/// A save the dialog lists.
#[derive(Clone, Debug, PartialEq)]
struct Listed {
    /// What the list calls it: its file name without the extension, with
    /// the whole file name after it where another has the same.
    name: String,
    file: PathBuf,
    header: SaveHeader,
}

/// The saves in `folder` with `extension`, in any case, whose headers can
/// be read, in the order listed.
fn read_folder(folder: &Path, extension: &str) -> Vec<Listed> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let ours = |path: &Path| {
        let ext = path.extension().and_then(|e| e.to_str());
        path.is_file() && ext.is_some_and(|e| e.eq_ignore_ascii_case(extension))
    };
    let files = entries.filter_map(|e| Some(e.ok()?.path()));
    let read = files
        .filter(|f| ours(f))
        .filter_map(|f| Some((SaveHeader::read(&f).ok()?, f)));
    named(read.map(|(h, f)| (f, h)).collect())
}

/// `saves` named as the list shows them, alphabetically.
fn named(saves: Vec<(PathBuf, SaveHeader)>) -> Vec<Listed> {
    let stem = |f: &Path| f.file_stem().map(|s| s.to_string_lossy().into_owned());
    let mut counts = HashMap::<String, usize>::new();
    for (file, _) in &saves {
        *counts.entry(stem(file).unwrap_or_default()).or_default() += 1;
    }
    let mut listed: Vec<Listed> = (saves.into_iter())
        .map(|(file, header)| {
            let mut name = stem(&file).unwrap_or_default();
            if counts[&name] > 1 {
                let whole = file.file_name().unwrap_or_default().to_string_lossy();
                name = format!("{name} [{whole}]");
            }
            Listed { name, file, header }
        })
        .collect();
    listed.sort_by_cached_key(|s| (s.name.to_lowercase(), s.name.clone()));
    listed
}

/// The save selected as the dialog opens: the one last loaded from its
/// folder, else the newest, else the first.
fn first_selected(saves: &[Listed], last: Option<&Path>) -> Option<usize> {
    let last = last.and_then(|l| saves.iter().position(|s| s.file == l));
    let dated = saves.iter().enumerate();
    let newest = dated
        .filter_map(|(i, s)| Some((s.header.saved?, i)))
        .max_by_key(|&(saved, _)| saved)
        .map(|(_, i)| i);
    last.or(newest).or((!saves.is_empty()).then_some(0))
}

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

/// What the dialog says, from the string tables.
struct Words {
    load: String,
    delete: String,
    cancel: String,
    delete_confirm: String,
    missing: String,
    wrong_kind: String,
    not_campaign: String,
    other_campaign: String,
    not_loaded: String,
    not_deleted: String,
    saved: String,
    source: String,
    file: String,
    time: String,
    unknown: String,
    world_war: String,
}

impl Words {
    fn of(strings: &tgdata::Strings) -> Words {
        let said = ui::said(strings);
        Words {
            load: said("menu_file_dialog_button_load_text", "Load"),
            delete: said(
                "menu_file_dialog_FileButtonDelete_Client_View_text",
                "Delete",
            ),
            cancel: said(
                "menu_file_dialog_FileButtonCancel_Client_View_text",
                "Cancel",
            ),
            delete_confirm: said("delete_confirm|s", "Delete %s?"),
            missing: said("load_error_missing_map|s", "File missing: '%s'"),
            wrong_kind: said("load_error_incorrect_map|s", "Incorrect map type: '%s'"),
            not_campaign: said(
                "staging_saved_game_not_campaign_map",
                "Saved Game is not a valid campaign map.",
            ),
            other_campaign: said(
                "failed_to_load_campaign_map",
                "Attempted to load a saved game that was for a different campaign",
            ),
            not_loaded: said("load_error|ss", "Error loading '%s': %s"),
            not_deleted: said(
                "ui_file_dialog_file_delete_failed|s",
                "Failed to delete file '%s'",
            ),
            saved: said("staging_map_preview_append_save|s", "%s (Save)"),
            source: said("staging_map_preview_source_of_a_saved_game", "Source"),
            file: said("staging_map_preview_file_name", "File"),
            time: said("staging_map_preview_time", "Time"),
            unknown: said("staging_map_preview_unknown_original_map", "Unknown"),
            world_war: said("staging_map_preview_source_metagame", "World War II"),
        }
    }

    /// What's said of `refusal` of the file shown as `path`.
    fn refused(&self, refusal: Refusal, path: &str) -> String {
        match refusal {
            Refusal::Missing => self.missing.replacen("%s", path, 1),
            Refusal::WrongKind => self.wrong_kind.replacen("%s", path, 1),
            Refusal::NotCampaign => self.not_campaign.clone(),
            Refusal::OtherCampaign => self.other_campaign.clone(),
        }
    }
}

/// The saves the open dialog lists, and which is selected.
#[derive(Resource)]
pub(super) struct Dialog {
    folder: PathBuf,
    /// The folder as messages show it, from the user folder.
    shown: String,
    extension: String,
    saves: Vec<Listed>,
    selected: Option<usize>,
    root: Entity,
    field: Entity,
}

impl Dialog {
    /// The file the box names, and how messages show it: the save
    /// selected, or else what's typed.
    fn chosen(&self, typed: &str) -> (PathBuf, String) {
        // A name that leaves the folder, or none, names no save in it.
        let outside = typed.is_empty() || typed == ".." || typed.contains(['/', '\\']);
        let name = match self.selected.and_then(|i| self.saves.get(i)) {
            Some(save) => save.file.file_name().unwrap_or_default().to_owned(),
            None if outside => typed.into(),
            None => format!("{typed}.{}", self.extension).into(),
        };
        if outside && self.selected.is_none() {
            return (self.folder.clone(), format!("{}/{typed}", self.shown));
        }
        let shown = format!("{}/{}", self.shown, name.to_string_lossy());
        (self.folder.join(name), shown)
    }
}

/// The save of each folder last loaded from it this run.
#[derive(Resource, Default)]
pub(super) struct LastLoaded(HashMap<PathBuf, PathBuf>);

/// A save in the list, by its place.
#[derive(Component)]
pub(super) struct Entry(usize);

/// Where the selected save's preview goes.
#[derive(Component)]
pub(super) struct Preview;

/// Opens the dialog on the saves of the campaign picked.
pub(super) fn open(
    mut commands: Commands,
    campaigns: Res<Campaigns>,
    progress: Res<Progress>,
    picked: Res<Picked>,
    last: Res<LastLoaded>,
    data: Res<Data>,
) {
    let (Some(c), Some(kept)) = (campaigns.list.get(picked.campaign), &campaigns.folder) else {
        return;
    };
    let Some(folder) = progress.saves(c.id.as_str()) else {
        return;
    };
    let saves = read_folder(&folder, &kept.extension);
    let selected = first_selected(&saves, last.0.get(&folder).map(PathBuf::as_path));
    let words = Words::of(&data.0.strings());
    let root = commands
        .spawn((DespawnOnExit(Screen::Campaign), ui::scrim(layer::DIALOG)))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            ui::panel(
                ui::Surface::Panel,
                Node {
                    width: px(760),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(24)),
                    row_gap: px(16),
                    border: UiRect::all(px(1)),
                    ..default()
                },
            ),
            ui::Edge::Card,
        ))
        .id();
    let row = commands
        .spawn((
            ChildOf(dialog),
            Node {
                height: px(320),
                column_gap: px(16),
                ..default()
            },
        ))
        .id();
    let list = commands
        .spawn((
            ChildOf(row),
            ui::well(Node {
                width: px(320),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(4)),
                row_gap: px(2),
                overflow: Overflow::scroll_y(),
                ..default()
            }),
            ScrollPosition::default(),
        ))
        .id();
    for (i, save) in saves.iter().enumerate() {
        let node = Node {
            padding: UiRect::axes(px(8), px(4)),
            flex_shrink: 0.0,
            ..default()
        };
        commands
            .spawn((
                ui::list_item(node),
                Entry(i),
                called(format!("load.save.{}", ui::slug(&save.name))),
                ChildOf(list),
                children![ui::text(save.name.clone(), Font::Body)],
            ))
            .insert(ui::Chosen(selected == Some(i)))
            .observe(click_entry);
    }
    commands.spawn((
        ChildOf(row),
        Preview,
        Node {
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            ..default()
        },
    ));
    let name = selected.map_or(String::new(), |i| saves[i].name.clone());
    let field = commands
        .spawn((
            ChildOf(dialog),
            field(Field::new(name, LONGEST), percent(100)),
            called("load.name"),
        ))
        .observe(
            |_: On<Entered>, mut commands: Commands, asked: Query<(), With<confirm::Question>>| {
                if asked.is_empty() {
                    commands.queue(load);
                }
            },
        )
        .id();
    commands.insert_resource(Focused(Some(field)));
    let buttons = commands
        .spawn((
            ChildOf(dialog),
            Node {
                column_gap: px(16),
                justify_content: JustifyContent::End,
                ..default()
            },
        ))
        .id();
    commands.spawn_button(
        buttons,
        words.load,
        Font::Large,
        "load.load",
        |_: On<Activate>, mut commands: Commands| commands.queue(load),
    );
    commands.spawn_button(
        buttons,
        words.delete,
        Font::Large,
        "load.delete",
        ask_delete,
    );
    commands.spawn_button(
        buttons,
        words.cancel,
        Font::Large,
        "load.cancel",
        |_: On<Activate>, mut commands: Commands| commands.queue(close),
    );
    commands.insert_resource(Dialog {
        shown: format!("{}/{}", kept.folder, c.id),
        folder,
        extension: kept.extension.clone(),
        saves,
        selected,
        root,
        field,
    });
}

/// Puts the save clicked in the name box, which selects it.
fn click_entry(
    activate: On<Activate>,
    entries: Query<&Entry>,
    dialog: Res<Dialog>,
    mut fields: Query<&mut Field>,
) {
    let (Ok(Entry(i)), Ok(mut field)) =
        (entries.get(activate.entity), fields.get_mut(dialog.field))
    else {
        return;
    };
    if let Some(save) = dialog.saves.get(*i) {
        field.text.clone_from(&save.name);
    }
}

/// Selects the save whose name is typed exactly, or none.
pub(super) fn follow_typing(fields: Query<&Field, Changed<Field>>, mut dialog: ResMut<Dialog>) {
    let Ok(field) = fields.get(dialog.field) else {
        return;
    };
    let matching = dialog.saves.iter().position(|s| s.name == field.text);
    // Left unchanged where it's so already, so the preview isn't drawn again.
    if dialog.selected != matching {
        dialog.selected = matching;
    }
}

/// Lights the save selected and shows its preview.
pub(super) fn show_selection(
    mut commands: Commands,
    dialog: Res<Dialog>,
    mut entries: Query<(&Entry, &mut ui::Chosen)>,
    preview: Query<Entity, With<Preview>>,
    data: Res<Data>,
    mut sources: Local<HashMap<String, Option<String>>>,
) {
    for (Entry(i), mut chosen) in &mut entries {
        chosen.set_if_neq(ui::Chosen(dialog.selected == Some(*i)));
    }
    let Ok(preview) = preview.single() else {
        return;
    };
    commands.entity(preview).despawn_related::<Children>();
    let Some(save) = dialog.selected.and_then(|i| dialog.saves.get(i)) else {
        return;
    };
    let game = &data.0;
    let words = Words::of(&game.strings());
    let source = sources.entry(save.header.map.clone()).or_insert_with(|| {
        let found = game.find_map(&save.header.map)?;
        tgmap::Brief::load(game, &found).ok().map(|b| b.name)
    });
    let source = match save.header.world_war() {
        true => words.world_war.clone(),
        false => source.clone().unwrap_or(words.unknown.clone()),
    };
    let (title, lines) = previewed(save, source, &words);
    commands.spawn((ChildOf(preview), label(title, Font::Heading, Ink::Body)));
    for (what, value) in lines {
        commands.spawn((
            ChildOf(preview),
            Node {
                column_gap: px(12),
                ..default()
            },
            children![
                (
                    Node {
                        width: px(64),
                        ..default()
                    },
                    children![label(what, Font::Body, Ink::Muted)],
                ),
                label(value, Font::Body, Ink::Body),
            ],
        ));
    }
}

/// A save's preview: its title, then each line's label and value, given
/// what it came from.
fn previewed(save: &Listed, source: String, words: &Words) -> (String, Vec<(String, String)>) {
    let title = match save.header.campaign {
        Some(_) => save.header.title.clone(),
        None => words.saved.replacen("%s", &save.header.title, 1),
    };
    let file = save.file.file_name().unwrap_or_default();
    let time = save.header.saved.map(shown_time).unwrap_or_default();
    let lines = vec![
        (words.source.clone(), source),
        (words.file.clone(), file.to_string_lossy().into_owned()),
        (words.time.clone(), time),
    ];
    (title, lines)
}

/// `time` in the system's time zone.
fn shown_time(time: SystemTime) -> String {
    let Ok(at) = jiff::Timestamp::try_from(time) else {
        return String::new();
    };
    let zoned = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    zoned.strftime("%Y-%m-%d %H:%M").to_string()
}

/// Keeps the keyboard from the name box while a question is asked over
/// the dialog.
pub(super) fn hold_keyboard(
    dialog: Res<Dialog>,
    questions: Query<(), With<confirm::Question>>,
    mut focused: ResMut<Focused>,
) {
    let wanted = questions.is_empty().then_some(dialog.field);
    if focused.0 != wanted {
        focused.0 = wanted;
    }
}

/// Closes the dialog on Escape, unless a question over it takes it.
pub(super) fn escape(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    questions: Query<(), With<confirm::Question>>,
    dialog: Option<Res<Dialog>>,
) {
    if dialog.is_some() && questions.is_empty() && keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        commands.queue(close);
    }
}

/// Takes the dialog down.
fn close(world: &mut World) {
    let Some(dialog) = world.remove_resource::<Dialog>() else {
        return;
    };
    if let Ok(root) = world.get_entity_mut(dialog.root) {
        root.despawn();
    }
    world.resource_mut::<Focused>().0 = None;
}

/// Puts `message` up over the dialog, answered Ok.
fn tell(world: &mut World, message: String) {
    let ok = world.resource::<confirm::Words>().ok.clone();
    let mut commands = world.commands();
    let asked = confirm::ask(&mut commands, Screen::Campaign, message);
    confirm::offer(
        &mut commands,
        asked,
        ok,
        "load.refused.ok",
        confirm::nothing,
    );
    world.flush();
}

/// Asks whether to delete the save selected.
fn ask_delete(
    _: On<Activate>,
    mut commands: Commands,
    dialog: Res<Dialog>,
    data: Res<Data>,
    confirm_words: Res<confirm::Words>,
) {
    let Some(save) = dialog.selected.and_then(|i| dialog.saves.get(i)) else {
        return;
    };
    let words = Words::of(&data.0.strings());
    let question = words.delete_confirm.replacen("%s", &save.name, 1);
    let file = save.file.clone();
    let yes = move |_: On<Activate>, mut commands: Commands| {
        let file = file.clone();
        commands.queue(move |world: &mut World| delete(world, &file));
    };
    confirm::confirm(
        &mut commands,
        &confirm_words,
        Screen::Campaign,
        question,
        yes,
    );
}

/// Deletes the save in `file`, and lists the saves again.
fn delete(world: &mut World, file: &Path) {
    if let Err(e) = std::fs::remove_file(file) {
        warn!("{}: {e}", file.display());
        let words = Words::of(&world.resource::<Data>().0.strings());
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        tell(world, words.not_deleted.replacen("%s", &name, 1));
        return;
    }
    close(world);
    if let Err(e) = world.run_system_cached(open) {
        error!("{e}");
    }
}

/// Loads the save the box names, or says why not.
fn load(world: &mut World) {
    let Some(dialog) = world.get_resource::<Dialog>() else {
        return;
    };
    let typed = world
        .get::<Field>(dialog.field)
        .map_or("", |f| f.text.as_str());
    let (file, shown) = dialog.chosen(typed.trim());
    let header = match dialog.selected.and_then(|i| dialog.saves.get(i)) {
        Some(save) => Some(save.header.clone()),
        None => SaveHeader::read(&file).ok(),
    };
    let folder = dialog.folder.clone();
    let game = world.resource::<Data>().0.clone();
    let words = Words::of(&game.strings());
    let from = world.resource::<Picked>().campaign;
    let checked = check(
        header.as_ref(),
        &world.resource::<Campaigns>().list,
        world.resource::<Progress>(),
        from,
    );
    let (campaign, mission) = match checked {
        Ok(at) => at,
        Err(refusal) => return tell(world, words.refused(refusal, &shown)),
    };
    let brief = match tgmap::Brief::load_saved(&game, &file) {
        Ok(brief) => brief,
        Err(e) => {
            error!("{e}");
            let said = words.not_loaded.replacen("%s", &shown, 1);
            return tell(world, said.replacen("%s", &e, 1));
        }
    };
    world
        .resource_mut::<LastLoaded>()
        .0
        .insert(folder, file.clone());
    close(world);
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
    use std::time::Duration;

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

    fn saved_at(seconds: u64) -> SaveHeader {
        SaveHeader {
            saved: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
            ..header(Some("allies"), Some(1), 6)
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
    fn saves_are_listed_by_name_alphabetically_and_alike_names_tell_their_files() {
        let saves = ["b.RCG", "a.rcg", "a.RCG", "c.RCG"]
            .map(|f| (PathBuf::from("saves").join(f), saved_at(0)));
        let names: Vec<_> = named(saves.into()).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["a [a.RCG]", "a [a.rcg]", "b", "c"]);
    }

    #[test]
    fn the_last_loaded_is_selected_else_the_newest_else_the_first() {
        let saves = named(vec![
            (PathBuf::from("a.RCG"), saved_at(10)),
            (PathBuf::from("b.RCG"), saved_at(30)),
            (PathBuf::from("c.RCG"), saved_at(20)),
        ]);
        assert_eq!(first_selected(&saves, Some(Path::new("c.RCG"))), Some(2));
        assert_eq!(first_selected(&saves, Some(Path::new("gone.RCG"))), Some(1));
        assert_eq!(first_selected(&saves, None), Some(1));
        let undated = named(vec![
            (PathBuf::from("b.RCG"), header(None, None, 6)),
            (PathBuf::from("a.RCG"), header(None, None, 6)),
        ]);
        assert_eq!(first_selected(&undated, None), Some(0));
        assert_eq!(first_selected(&[], None), None);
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

    #[test]
    fn a_campaign_saves_preview_is_its_title_source_file_and_time() {
        let words = Words::of(&tgdata::Strings::default());
        let save = Listed {
            name: "mine".into(),
            file: PathBuf::from("saves/mine.RCG"),
            header: saved_at(0),
        };
        let (title, lines) = previewed(&save, "El Alamein".into(), &words);
        assert_eq!(title, "Battle of El Alamein");
        let labels: Vec<_> = lines.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["Source", "File", "Time"]);
        assert_eq!(lines[1].1, "mine.RCG");
        assert!(!lines[2].1.is_empty());
        let skirmish = Listed {
            header: header(None, None, 2),
            ..save
        };
        assert_eq!(
            previewed(&skirmish, String::new(), &words).0,
            "Battle of El Alamein (Save)"
        );
    }
}
