//! Playing over the local network: the LAN screen, which lists the games
//! hosts on the network answer for, and creating, finding and joining
//! one, which leads to its lobby.

use std::net::{SocketAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use tghost::{Entry, Lobby, NotJoined, Refusal, Staging};
use tgnet::lan::{Advert, Advertiser, Found, Search};

use crate::handover::Reachable;

use crate::fields::{Entered, Field, field};
use crate::messages::filled;
use crate::orders::Line;
use crate::ui::{self, ButtonId, Font, Ink, SpawnButton, Surface, called, label, panel, text};
use crate::{Data, Nickname, Screen, confirm, menu};

/// The port a host takes joins on unless it's taken, as the game's
/// `HostPortDefault`, and how many after it are tried.
pub const PORT: u16 = 7290;
const PORTS_TRIED: u16 = 10;

/// How long a search for games waits for answers.
const SEARCHING: Duration = Duration::from_secs(1);

/// How long after a search ends the list searches again by itself, as
/// the game's `GameSpyLANLobbyRefreshTime`.
const SEARCH_AGAIN: Duration = Duration::from_secs(15);

/// How long a join is waited on, as the game's `JoinTimeout`.
const JOIN_TIMEOUT: u64 = 60;

/// The fewest and most players a game is made for, as the game's
/// `MultiplayerMinNumPlayers` and `MultiplayerMaxNumPlayers`.
const FEWEST: usize = 2;
const MOST: usize = 12;

/// The most characters a game's name, password or address takes.
const LONGEST: usize = 512;

pub struct LanPlugin;

impl Plugin for LanPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Browser>()
            .init_resource::<Made>()
            .add_systems(
                OnEnter(Screen::Lan),
                (
                    forget,
                    spawn,
                    refresh_now,
                    tell_notice,
                    crate::naming::ask_first,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    search,
                    show_games.run_if(resource_changed::<Browser>),
                    join,
                    hear_info,
                )
                    .chain()
                    .run_if(in_state(Screen::Lan)),
            )
            .add_systems(Update, host.run_if(resource_exists::<Hosting>))
            .add_systems(
                Update,
                show_choosing.run_if(resource_exists_and_changed::<Choosing>),
            )
            .add_systems(OnEnter(Screen::MainMenu), stop_hosting);
    }
}

/// What the screens say, as the game's data has it.
#[derive(Resource)]
pub struct Words {
    joining: String,
    timeout: String,
    password: String,
    wrong_password: String,
    choose: String,
    exit: String,
    default_name: String,
    connect_failed: String,
    unresolved: String,
    cancel: String,
    pub(crate) failed: String,
    refusals: Refusals,
    pub(crate) kicked: String,
    info: InfoWords,
    settings: SettingsWords,
}

/// What Game Info says.
struct InfoWords {
    title: String,
    ping: String,
    status: String,
    open: String,
    closed: String,
    incompatible: String,
    version: String,
    map: String,
    map_size: String,
    players: String,
    teams: String,
    time: String,
    language: String,
    password: String,
    required: String,
    observers: String,
    yes: String,
    world_rules: String,
    close: String,
}

struct Refusals {
    not_original: String,
    full: String,
    version: String,
    in_progress: String,
    sources: String,
    mods: String,
    data: String,
}

impl Words {
    pub fn of(strings: &tgdata::Strings) -> Self {
        let said = ui::said(strings);
        Words {
            joining: said(
                "ui_lobby_joining_game_format|s",
                "Joining '%s', please wait ...",
            ),
            timeout: said("ui_lobby_join_timeout|d", "Timeout in %d seconds"),
            password: said(
                "networking_disconnect_prompt_password",
                "Enter Game Password",
            ),
            wrong_password: said(
                "networking_disconnect_prompt_incorrect_password",
                "Incorrect Game Password.  Enter Game Password",
            ),
            choose: said(
                "ui_lobby_select_server",
                "Please choose a game to connect to",
            ),
            exit: said("ui_lobby_confirm_exit", "Exit Lobby?"),
            default_name: said("ui_lobby_default_game_name|s", "%s's Game"),
            connect_failed: said("ui_lobby_connect_failed", "Connection to game failed"),
            unresolved: said(
                "ui_lobby_join_direct_failed|s",
                "Could not resolve %s to an IP address",
            ),
            kicked: said(
                "networking_disconnect_kicked",
                "You were kicked from the game",
            ),
            cancel: said("button_cancel", "Cancel"),
            failed: said("failed_to_create_map", "Failed to create map"),
            settings: SettingsWords {
                title: said(
                    "multiplayer_options_dialog_TitleLabel_Label_text",
                    "Multiplayer Options",
                ),
                ok: said("multiplayer_options_dialog_OkButton_Client_View_text", "Ok"),
                cancel: said(
                    "multiplayer_options_dialog_CancelButton_Client_View_text",
                    "Cancel",
                ),
            },
            info: InfoWords {
                title: "Game Info".into(),
                ping: said("server_info_dialog_text_ping", "Ping"),
                status: said("server_info_dialog_text_status", "Status"),
                open: said("ui_server_info_status_open", "Open"),
                closed: said("ui_server_info_status_closed", "Closed"),
                incompatible: said("ui_server_info_status_incompatible", "Incompatible"),
                version: said("server_info_dialog_text_version", "Version"),
                map: said("gs_gametype_map", "Map"),
                map_size: said("server_info_dialog_text_mapsize", "Map Size"),
                players: said("server_info_dialog_text_players", "Players"),
                teams: said("server_info_dialog_text_teammanagement", "Teams"),
                time: said("server_info_dialog_text_elapsed_time", "Game Time"),
                language: said("server_info_dialog_text_language", "Language"),
                password: said("server_info_dialog_text_password", "Password"),
                required: said("ui_server_info_password_required", "Required"),
                observers: said(
                    "server_info_dialog_text_observersallowed",
                    "Allow Observers",
                ),
                yes: said("true", "True"),
                world_rules: "World Rules".into(),
                close: said("server_info_dialog_CloseButton_Client_View_text", "Close"),
            },
            refusals: Refusals {
                not_original: said(
                    "networking_disconnect_prompt_not_original_host",
                    "Cannot join a game where the current host is different from the original host",
                ),
                full: said("networking_disconnect_game_full", "Game is full"),
                version: said("networking_disconnect_wrong_version", "Incorrect Version"),
                in_progress: said(
                    "networking_disconnect_game_in_progress",
                    "Game is already in progress",
                ),
                sources: said(
                    "networking_disconnect_bad_depot_checksums",
                    "Bad Depot Checksums - Versions Incompatible",
                ),
                mods: said(
                    "networking_disconnect_wrong_mods",
                    "The game is using a mod you do not have",
                ),
                data: said(
                    "networking_disconnect_bad_data_checksums",
                    "Bad Data Checksums - Versions Incompatible",
                ),
            },
        }
    }

    /// What a joiner is told for `refusal`.
    fn refused(&self, refusal: Refusal) -> String {
        let r = &self.refusals;
        match refusal {
            Refusal::Full => r.full.clone(),
            Refusal::Protocol(_) | Refusal::Version => r.version.clone(),
            Refusal::Sources => r.sources.clone(),
            Refusal::Mods => r.mods.clone(),
            Refusal::Data => r.data.clone(),
            Refusal::Begun => r.in_progress.clone(),
            Refusal::Kicked => self.kicked.clone(),
            Refusal::Password => self.password.clone(),
            Refusal::NotOriginal => r.not_original.clone(),
            Refusal::Lost | Refusal::NoPlayer(_) | Refusal::Taken(_) => self.connect_failed.clone(),
        }
    }
}

words_default!(Words);

/// The games found on the network, and the search for more.
#[derive(Resource, Default)]
struct Browser {
    search: Option<Search>,
    /// The games that have answered this search, by where they're joined.
    answered: Vec<SocketAddr>,
    /// Whether this search keeps the games already listed.
    keeps: bool,
    games: Vec<Found>,
    selected: Option<SocketAddr>,
    /// When a game was last pressed, for a second press to join it.
    pressed: Option<(SocketAddr, Instant)>,
    /// When the last search ended.
    ended: Option<Instant>,
}

/// What the person last made a game as, and joined directly, kept with
/// the options.
#[derive(Resource)]
pub(crate) struct Made {
    /// The name, unless it's the default, which follows the nickname.
    name: Option<String>,
    password: String,
    most: usize,
    observers: bool,
    address: String,
    port: String,
}

impl Default for Made {
    fn default() -> Self {
        Made {
            name: None,
            password: String::new(),
            most: FEWEST,
            observers: true,
            address: String::new(),
            port: PORT.to_string(),
        }
    }
}

impl Made {
    /// As the options keep it: a name left as the default is kept empty,
    /// so that one kept before is let go.
    pub(crate) fn kept(&self) -> crate::saved::Lan {
        crate::saved::Lan {
            game_name: Some(self.name.clone().unwrap_or_default()),
            password: Some(self.password.clone()),
            most_players: Some(self.most),
            observers: Some(self.observers),
            join_address: Some(self.address.clone()),
            join_port: Some(self.port.clone()),
        }
    }

    /// Starts as `kept` has it, passing over what no longer makes sense.
    pub(crate) fn take(&mut self, kept: &crate::saved::Lan) {
        let text = |s: &String| s.chars().take(LONGEST).collect::<String>();
        if let Some(name) = &kept.game_name {
            self.name = Some(text(name)).filter(|n| !n.trim().is_empty());
        }
        if let Some(password) = &kept.password {
            self.password = text(password);
        }
        if let Some(most) = kept.most_players {
            self.most = most.clamp(FEWEST, MOST);
        }
        if let Some(on) = kept.observers {
            self.observers = on;
        }
        if let Some(address) = &kept.join_address {
            self.address = text(address);
        }
        let digits = |p: &String| p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit());
        if let Some(port) = &kept.join_port
            && digits(port)
            && port.parse::<u16>().is_ok_and(|p| p > 0)
        {
            self.port.clone_from(port);
        }
    }
}

/// A join under way.
#[derive(Resource)]
struct Joining {
    /// What the game is called on the list, or the address typed.
    name: String,
    at: SocketAddr,
    password: String,
    started: Instant,
    step: Step,
    /// The box saying so.
    shown: Entity,
    /// Where the machine listens for others in the game, should the host
    /// go.
    reachable: Option<Reachable>,
}

enum Step {
    Connecting(tgnet::quic::Dialling),
    Asking(Line),
    /// Taken, to move it on.
    Between,
}

/// The game hosted here, while it's being set up and then played: the
/// listener, its lobby until launch, and its answer to searches.
#[derive(Resource)]
pub(crate) struct Hosting {
    listener: tgnet::quic::Listener,
    pub(crate) lobby: Option<Lobby<Line>>,
    /// Its lobby while the match it launched is played, to go back to.
    pub(crate) launched: Option<Lobby<Line>>,
    advertiser: Option<Advertiser>,
    port: u16,
    /// This machine's release and language, which its game is advertised
    /// as.
    version: String,
    language: String,
    /// What's advertised of the map chosen, by its name in the game's data
    /// and the random map played in its place, if any.
    map: Option<(MapChoice, MapFacts)>,
    /// Whether its lobby has counted down to launch.
    pub(crate) launch: bool,
}

/// A map by its name in the game's data, and the random map played in its
/// place, if any.
type MapChoice = (String, Option<tgmap::RandomMap>);

/// What a host advertises of its map.
#[derive(Default)]
struct MapFacts {
    size: Option<[u32; 2]>,
    players: Vec<tgmap::Player>,
    /// The world rules it fixes, by id.
    fixed: Vec<tgdata::Id>,
}

impl MapFacts {
    fn of(data: &tgdata::GameData, (map, random): &MapChoice) -> MapFacts {
        match crate::lobby::brief(data, map, random.as_ref()) {
            Ok(brief) => MapFacts {
                size: brief.size.map(|s| s.map(|n| n.round() as u32)),
                players: brief.players,
                fixed: brief.rules.fixed,
            },
            Err(e) => {
                warn!("can't tell the network about the map: {e}");
                MapFacts::default()
            }
        }
    }
}

/// The person's end of a game being set up, and where its host is if
/// that's elsewhere.
#[derive(Resource)]
pub(crate) struct Staged {
    pub(crate) entry: Entry<Line>,
    pub(crate) at: Option<String>,
}

impl Staged {
    /// Asks the host for `choice`.
    pub(crate) fn choose(&mut self, choice: tghost::Choice) {
        // A host that's gone is found so as the lobby next hears from it.
        let _ = self.entry.choose(choice);
    }

    /// Whether the person runs the host.
    pub(crate) fn hosting(&self) -> bool {
        let me = self.entry.me();
        self.entry.staging().guest(me).is_some_and(|g| g.host)
    }
}

/// A game's row in the list.
#[derive(Component)]
struct GameRow(SocketAddr);

/// Where the games are listed.
#[derive(Component)]
struct GameList;

/// The joining box's words.
#[derive(Component)]
struct JoiningText;

/// The fields of the dialog up.
#[derive(Component, PartialEq)]
enum FieldOf {
    Name,
    Password,
    Address,
    Port,
}

/// The create dialog's choices that aren't typed.
#[derive(Component)]
struct MostShown;
#[derive(Component)]
struct ObserversShown;

/// Takes away whatever was left of a game here or joined.
fn forget(mut commands: Commands) {
    commands.remove_resource::<InfoAsked>();
    commands.remove_resource::<crate::lobby::Lobby>();
    commands.remove_resource::<Joining>();
    commands.remove_resource::<Staged>();
    commands.remove_resource::<Hosting>();
    commands.remove_resource::<crate::returning::Returning>();
    commands.remove_resource::<crate::returning::LaunchedFrom>();
    crate::handover::forget(&mut commands);
}

fn stop_hosting(mut commands: Commands) {
    commands.remove_resource::<Hosting>();
    commands.remove_resource::<Staged>();
    commands.remove_resource::<crate::returning::Returning>();
    commands.remove_resource::<crate::returning::LaunchedFrom>();
    crate::handover::forget(&mut commands);
}

fn spawn(mut commands: Commands) {
    commands.spawn((Camera2d, DespawnOnExit(Screen::Lan)));
    let root = commands
        .spawn((
            DespawnOnExit(Screen::Lan),
            Node {
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(16)),
                column_gap: px(16),
                ..default()
            },
        ))
        .id();
    let left = commands
        .spawn((
            ChildOf(root),
            panel(
                Surface::Panel,
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(16)),
                    row_gap: px(8),
                    ..default()
                },
            ),
        ))
        .id();
    let header = commands.spawn((ChildOf(left), row())).id();
    for (words, width) in COLUMNS {
        commands.spawn((
            ChildOf(header),
            cell(width),
            children![label(words, Font::Body, Ink::Muted)],
        ));
    }
    commands.spawn((
        ChildOf(left),
        GameList,
        Node {
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ));
    let under = commands
        .spawn((
            ChildOf(left),
            Node {
                column_gap: px(12),
                ..default()
            },
        ))
        .id();
    commands.spawn_button(under, "Refresh", Font::Body, "lan.refresh", refresh);
    commands.spawn_button(
        under,
        "Game Info",
        Font::Body,
        "lan.game-info",
        |_: On<Activate>, browser: Res<Browser>, mut commands: Commands| {
            if let Some(at) = browser.selected {
                ask_info(&mut commands, at);
            }
        },
    );
    let column = commands.spawn((ChildOf(root), menu::side())).id();
    commands.spawn_button(column, "Create", Font::Large, "lan.create", open_create);
    commands.spawn_button(column, "Join", Font::Large, "lan.join", join_selected);
    commands.spawn_button(
        column,
        "Join Direct",
        Font::Large,
        "lan.join-direct",
        open_join_direct,
    );
    commands.spawn_button(
        column,
        "Options",
        Font::Large,
        "lan.options",
        menu::go(Screen::Options),
    );
    commands.spawn((ChildOf(column), menu::spacer()));
    commands.spawn_button(column, "Exit", Font::Large, "lan.exit", ask_exit);
}

/// The list's columns, with their widths.
const COLUMNS: [(&str, f32); 5] = [
    ("", 24.0),
    ("Game Name", 320.0),
    ("Players", 90.0),
    ("Ping", 60.0),
    ("Map Name", 320.0),
];

fn row() -> Node {
    Node {
        column_gap: px(8),
        padding: UiRect::axes(px(8), px(4)),
        ..default()
    }
}

fn cell(width: f32) -> Node {
    Node {
        width: px(width),
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    }
}

fn ask_exit(
    _: On<Activate>,
    mut commands: Commands,
    words: Res<Words>,
    confirm: Res<confirm::Words>,
) {
    confirm::confirm(
        &mut commands,
        &confirm,
        Screen::Lan,
        words.exit.clone(),
        menu::open(menu::MenuPage::Multiplayer),
    );
}

fn refresh_now(mut browser: ResMut<Browser>) {
    start_search(&mut browser, false);
}

fn refresh(_: On<Activate>, browser: ResMut<Browser>) {
    refresh_now(browser);
}

/// Starts a search, stopping any under way: a fresh one empties the list,
/// and one that `keeps` it updates the games that answer and drops those
/// that don't.
fn start_search(browser: &mut Browser, keeps: bool) {
    if !keeps {
        browser.games.clear();
        browser.selected = None;
    }
    browser.keeps = keeps;
    browser.answered.clear();
    browser.search = match Search::start() {
        Ok(search) => Some(search),
        Err(e) => {
            warn!("can't search the network for games: {e}");
            None
        }
    };
    browser.ended = None;
}

/// Gathers the answers to the search under way, ending it once it's had
/// time to hear them all, and searches again a while after.
fn search(mut browser: ResMut<Browser>, joining: Option<Res<Joining>>) {
    // Polled without marking the browser changed, so the list's rows are
    // brought in line only when there's something new to show.
    let Some(search) = browser.bypass_change_detection().search.as_mut() else {
        let due = browser.ended.is_some_and(|e| e.elapsed() >= SEARCH_AGAIN);
        if due && joining.is_none() {
            start_search(&mut browser, true);
        }
        return;
    };
    let found = search.found();
    let over = search.age() >= SEARCHING;
    if found.is_empty() && !over {
        return;
    }
    for game in found {
        if game.advert.most == 0 {
            continue;
        }
        browser.answered.push(game.at);
        // The game here answers both the broadcast and the query to this
        // machine: one row, by the address the network sees.
        let same = |g: &Found| {
            g.at == game.at
                || (g.at.port() == game.at.port()
                    // Answered a moment apart, its game time may differ.
                    && Advert { seconds: 0, ..g.advert.clone() }
                        == Advert { seconds: 0, ..game.advert.clone() }
                    && (g.at.ip().is_loopback() || game.at.ip().is_loopback()))
        };
        let browser = &mut *browser;
        match browser.games.iter_mut().find(|g| same(g)) {
            Some(listed) if game.at.ip().is_loopback() && !listed.at.ip().is_loopback() => {}
            Some(listed) => {
                // Heard again by another address, it stays chosen.
                if browser.selected == Some(listed.at) {
                    browser.selected = Some(game.at);
                }
                *listed = game;
            }
            None => browser.games.push(game),
        }
    }
    if over {
        if browser.keeps {
            let answered = std::mem::take(&mut browser.answered);
            browser.games.retain(|g| answered.contains(&g.at));
        }
        browser.search = None;
        browser.ended = Some(Instant::now());
    }
}

#[allow(clippy::too_many_arguments)]
fn show_games(
    mut commands: Commands,
    browser: Res<Browser>,
    list: Single<(Entity, Option<&Children>), With<GameList>>,
    mut rows: Rows,
    mut parts: Parts,
    look: Res<crate::connection::Look>,
    data: Res<Data>,
    mut version: Local<Option<String>>,
) {
    let version = version.get_or_insert_with(|| data.0.install().version);
    let (list, children) = *list;
    let shown = Shown {
        browser: &browser,
        look: &look,
        version,
    };
    show_rows(&mut commands, shown, list, children, &mut rows, &mut parts);
}

/// What the list's rows are drawn from.
#[derive(Clone, Copy)]
struct Shown<'a> {
    browser: &'a Browser,
    look: &'a crate::connection::Look,
    version: &'a str,
}

/// What a row shows of a game that its answers can change.
struct RowLook {
    id: ButtonId,
    chosen: bool,
    cells: [(String, Color); 3],
    ping: Option<Handle<Image>>,
    map: String,
}

impl Shown<'_> {
    fn row(&self, game: &Found) -> RowLook {
        let advert = &game.advert;
        let ink = match (advert.compatible(self.version), advert.playing) {
            (false, _) => Color::srgb(1.0, 0.2, 0.2),
            (true, true) => Color::srgb(0.6, 0.6, 0.6),
            (true, false) => Color::WHITE,
        };
        let lock = match advert.locked {
            true => "*",
            false => "",
        };
        RowLook {
            id: called(format!("lan.game.{}", ui::slug(&advert.name))),
            chosen: self.browser.selected == Some(game.at),
            cells: [
                (lock.into(), Color::WHITE),
                (advert.name.clone(), ink),
                (format!("{}/{}", advert.people, advert.most), Color::WHITE),
            ],
            ping: self.look.ping_glyph(game.ping.as_millis() as u32),
            map: tgdata::map_title(&advert.map).to_string(),
        }
    }
}

/// The list's rows.
type Rows<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GameRow,
        &'static RowParts,
        &'static mut ButtonId,
        &'static mut ui::Chosen,
    ),
>;

/// The parts of rows, to change in place.
type Parts<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static mut Text>,
        Option<&'static mut TextColor>,
        Option<&'static mut ImageNode>,
        Option<&'static mut Node>,
    ),
>;

/// The entities of a row that change with its game's answers.
#[derive(Component)]
struct RowParts {
    cells: [Entity; 3],
    ping: Entity,
    map: Entity,
}

/// Brings the list's rows in line with the games found: each game keeps
/// its row while it's listed, changed in place, since a row respawned
/// between a press and its release loses the click.
fn show_rows(
    commands: &mut Commands,
    shown: Shown,
    list: Entity,
    children: Option<&Children>,
    rows: &mut Rows,
    parts: &mut Parts,
) {
    let games = &shown.browser.games;
    let mut kept = std::collections::HashMap::new();
    for (entity, GameRow(at), ..) in rows.iter() {
        match games.iter().any(|g| g.at == *at) {
            true => {
                kept.insert(*at, entity);
            }
            false => commands.entity(entity).despawn(),
        }
    }
    // Rows kept stay where they are and new ones go at the end, so the
    // list's put in order only when a game's place in it has changed.
    let mut placed: Vec<Entity> = children.map_or(Vec::new(), |c| {
        c.iter().filter(|e| kept.values().any(|k| k == e)).collect()
    });
    let mut order = Vec::with_capacity(games.len());
    for game in games {
        let look = shown.row(game);
        let row = match kept.get(&game.at) {
            Some(&row) => {
                update_row(rows, parts, row, look);
                row
            }
            None => {
                let row = spawn_row(commands, list, game.at, look);
                placed.push(row);
                row
            }
        };
        order.push(row);
    }
    if placed != order {
        commands.entity(list).replace_children(&order);
    }
}

fn spawn_row(commands: &mut Commands, list: Entity, at: SocketAddr, look: RowLook) -> Entity {
    let line = commands
        .spawn((
            ChildOf(list),
            ui::clickable(ui::card(row())),
            GameRow(at),
            look.id,
        ))
        .insert(ui::Chosen(look.chosen))
        .observe(press_game)
        .observe(right_click_game)
        .id();
    let mut cells = [Entity::PLACEHOLDER; 3];
    for ((text, (words, colour)), (_, width)) in cells.iter_mut().zip(look.cells).zip(COLUMNS) {
        *text = commands.spawn(ui::coloured(words, Font::Body, colour)).id();
        commands
            .spawn((ChildOf(line), cell(width)))
            .add_child(*text);
    }
    let glyph = commands.spawn((ChildOf(line), cell(COLUMNS[3].1))).id();
    let ping = commands
        .spawn((
            ChildOf(glyph),
            ImageNode::new(look.ping.clone().unwrap_or_default()),
            Node {
                display: shown_if(look.ping.is_some()),
                ..default()
            },
        ))
        .id();
    let map = commands.spawn(label(look.map, Font::Body, Ink::Body)).id();
    commands
        .spawn((ChildOf(line), cell(COLUMNS[4].1)))
        .add_child(map);
    commands.entity(line).insert(RowParts { cells, ping, map });
    line
}

/// Lays out a ping glyph only when there's one to draw.
fn shown_if(drawn: bool) -> Display {
    match drawn {
        true => Display::Flex,
        false => Display::None,
    }
}

fn update_row(rows: &mut Rows, parts: &mut Parts, row: Entity, look: RowLook) {
    let Ok((_, _, row_parts, mut id, mut chosen)) = rows.get_mut(row) else {
        return;
    };
    id.set_if_neq(look.id);
    chosen.set_if_neq(ui::Chosen(look.chosen));
    let RowParts { cells, ping, map } = *row_parts;
    for (entity, (words, colour)) in cells.into_iter().zip(look.cells) {
        if let Ok((Some(mut text), Some(mut ink), ..)) = parts.get_mut(entity) {
            if text.0 != words {
                text.0 = words;
            }
            ink.set_if_neq(TextColor(colour));
        }
    }
    if let Ok((_, _, Some(mut image), Some(mut node))) = parts.get_mut(ping) {
        let display = shown_if(look.ping.is_some());
        if node.display != display {
            node.display = display;
        }
        if let Some(glyph) = look.ping
            && image.image != glyph
        {
            image.image = glyph;
        }
    }
    if let Ok((Some(mut text), ..)) = parts.get_mut(map)
        && text.0 != look.map
    {
        text.0 = look.map;
    }
}

/// Selects the game pressed, or joins it on a second press.
fn press_game(
    pressed: On<Activate>,
    rows: Query<&GameRow>,
    mut browser: ResMut<Browser>,
    mut commands: Commands,
    words: Res<Words>,
    joining: Option<Res<Joining>>,
) {
    let Ok(GameRow(at)) = rows.get(pressed.entity) else {
        return;
    };
    let again = browser
        .pressed
        .is_some_and(|(was, when)| was == *at && when.elapsed() < Duration::from_millis(400));
    browser.pressed = Some((*at, Instant::now()));
    browser.selected = Some(*at);
    if again && joining.is_none() {
        let name = game_name(&browser, *at);
        start_join(&mut commands, &words, name, *at, String::new());
    }
}

/// Selects the game right-clicked and asks for its Game Info.
fn right_click_game(
    click: On<PointerClick>,
    rows: Query<&GameRow>,
    mut browser: ResMut<Browser>,
    mut commands: Commands,
) {
    if click.button != PointerButton::Secondary {
        return;
    }
    let Ok(GameRow(at)) = rows.get(click.entity) else {
        return;
    };
    browser.selected = Some(*at);
    ask_info(&mut commands, *at);
}

/// The game Game Info last asked for its details, until they come.
#[derive(Resource)]
struct InfoAsked {
    at: SocketAddr,
    search: Search,
}

/// Asks the game found at `at` for its details, for Game Info, in place of
/// any asked before.
fn ask_info(commands: &mut Commands, at: SocketAddr) {
    match Search::of(at) {
        Ok(search) => commands.insert_resource(InfoAsked { at, search }),
        Err(e) => warn!("can't ask {at} about its game: {e}"),
    }
}

/// Opens Game Info once the game asked answers, or gives up on it
/// quietly if it doesn't.
fn hear_info(
    mut commands: Commands,
    asked: Option<ResMut<InfoAsked>>,
    words: Res<Words>,
    data: Res<Data>,
    open: Query<Entity, With<InfoDialog>>,
) {
    let Some(mut asked) = asked else {
        return;
    };
    let at = asked.at;
    let found = asked.search.found().into_iter().find(|f| f.at == at);
    if let Some(found) = found {
        commands.remove_resource::<InfoAsked>();
        for dialog in &open {
            commands.entity(dialog).despawn();
        }
        show_info(&mut commands, &words.info, &data.0, &found);
    } else if asked.search.age() >= SEARCHING {
        commands.remove_resource::<InfoAsked>();
    }
}

/// Marks Game Info's dialog.
#[derive(Component)]
struct InfoDialog;

/// The width of Game Info's labels, from which its values start, as the
/// dialog's `column_width`.
const INFO_COLUMN: f32 = 150.0;

/// Opens Game Info on the game `found`.
fn show_info(commands: &mut Commands, words: &InfoWords, data: &tgdata::GameData, found: &Found) {
    let advert = &found.advert;
    let asked = confirm::ask(commands, Screen::Lan, words.title.clone());
    commands.entity(asked.root()).insert(InfoDialog);
    let dialog = asked.dialog();
    let mut lines: Vec<(String, String)> = vec![
        (String::new(), advert.name.clone()),
        (words.ping.clone(), format!("{}ms", found.ping.as_millis())),
    ];
    let version = data.install().version;
    let status = match (advert.compatible(&version), advert.playing) {
        (false, _) => &words.incompatible,
        (true, true) => &words.closed,
        (true, false) => &words.open,
    };
    lines.push((words.status.clone(), status.clone()));
    lines.push((words.version.clone(), advert.version.clone()));
    let own = (data.find_map(&advert.map)).and_then(|m| tgmap::Brief::load(data, &m).ok());
    let map = own.map_or_else(|| tgdata::map_title(&advert.map).to_string(), |b| b.name);
    lines.push((words.map.clone(), map));
    if let Some([w, h]) = advert.size {
        lines.push((words.map_size.clone(), format!("{w}x{h}")));
    }
    let players = format!("{}/{}", advert.people, advert.most);
    lines.push((words.players.clone(), players));
    if !advert.teams.is_empty() {
        let teams: Vec<String> = advert.teams.iter().map(u32::to_string).collect();
        lines.push((words.teams.clone(), teams.join("v")));
    }
    let time = crate::times::written(advert.seconds as f32);
    lines.push((words.time.clone(), time));
    lines.push((words.language.clone(), advert.language.clone()));
    if advert.locked {
        lines.push((words.password.clone(), words.required.clone()));
    }
    if advert.observers {
        lines.push((words.observers.clone(), words.yes.clone()));
    }
    info_lines(commands, dialog, lines);
    commands.spawn((
        ChildOf(dialog),
        label(words.world_rules.clone(), Font::Body, Ink::Muted),
    ));
    info_lines(commands, dialog, data.rules_shown(&advert.rules));
    commands.spawn((
        ChildOf(dialog),
        label(words.players.clone(), Font::Body, Ink::Muted),
    ));
    let names = advert
        .players
        .iter()
        .map(|n| (String::new(), format!(" {n}")));
    info_lines(commands, dialog, names.collect());
    confirm::offer(
        commands,
        asked,
        words.close.clone(),
        "lan.game-info.close",
        confirm::nothing,
    );
}

/// Game Info's lines, each a label, then its value from a fixed column; a
/// line without a label is its value alone.
fn info_lines(commands: &mut Commands, dialog: Entity, lines: Vec<(String, String)>) {
    let panel = commands
        .spawn((
            ChildOf(dialog),
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    for (name, value) in lines {
        let line = commands.spawn((ChildOf(panel), Node::default())).id();
        if !name.is_empty() {
            commands.spawn((
                ChildOf(line),
                cell(INFO_COLUMN),
                children![ui::coloured(name, Font::Body, Color::WHITE)],
            ));
        }
        commands.spawn((ChildOf(line), ui::coloured(value, Font::Body, Color::WHITE)));
    }
}

/// What a game is called on the list, or its address if it has no name.
fn game_name(browser: &Browser, at: SocketAddr) -> String {
    let game = browser.games.iter().find(|g| g.at == at);
    match game.map(|g| g.advert.name.clone()) {
        Some(name) if !name.is_empty() => name,
        _ => at.to_string(),
    }
}

fn join_selected(
    _: On<Activate>,
    browser: Res<Browser>,
    mut commands: Commands,
    words: Res<Words>,
    confirm: Res<confirm::Words>,
    joining: Option<Res<Joining>>,
) {
    if joining.is_some() {
        return;
    }
    let Some(at) = browser.selected else {
        notice(&mut commands, &confirm, words.choose.clone());
        return;
    };
    let name = game_name(&browser, at);
    start_join(&mut commands, &words, name, at, String::new());
}

/// Something to tell the person in an OK box once they're back on the LAN
/// screen.
#[derive(Resource)]
pub(crate) struct Notice(pub(crate) String);

fn tell_notice(mut commands: Commands, notice: Option<Res<Notice>>, confirm: Res<confirm::Words>) {
    if let Some(notice) = notice {
        self::notice(&mut commands, &confirm, notice.0.clone());
        commands.remove_resource::<Notice>();
    }
}

/// An OK box saying `words`, leaving the person on the LAN screen.
pub(crate) fn notice(commands: &mut Commands, confirm: &confirm::Words, words: String) {
    notice_on(commands, confirm, Screen::Lan, words);
}

/// As [`notice`], on `screen`.
pub(crate) fn notice_on(
    commands: &mut Commands,
    confirm: &confirm::Words,
    screen: Screen,
    words: String,
) {
    let asked = confirm::ask(commands, screen, words);
    let ok = confirm::offer(
        commands,
        asked,
        confirm.ok.clone(),
        "notice.ok",
        confirm::nothing,
    );
    confirm::accepts(commands, ok);
}

/// Starts joining the game at `at`, called `name`, with `password`.
fn start_join(
    commands: &mut Commands,
    words: &Words,
    name: String,
    at: SocketAddr,
    password: String,
) {
    let asked = confirm::ask(commands, Screen::Lan, filled(&words.joining, &[&name]));
    let timeout = filled(&words.timeout, &[&JOIN_TIMEOUT.to_string()]);
    commands.spawn((
        ChildOf(asked.dialog()),
        JoiningText,
        text(timeout, Font::Body),
    ));
    confirm::offer(
        commands,
        asked,
        words.cancel.clone(),
        "lan.joining.cancel",
        cancel_join,
    );
    let reachable = Reachable::listen().inspect_err(|e| warn!("can't listen for others: {e}"));
    let (step, reachable) = match reachable {
        Ok(reachable) => (Step::Connecting(reachable.dial_host(at)), Some(reachable)),
        // Failing to join at once.
        Err(_) => (Step::Between, None),
    };
    commands.insert_resource(Joining {
        name,
        at,
        password,
        started: Instant::now(),
        step,
        shown: asked.root(),
        reachable,
    });
}

fn cancel_join(_: On<Activate>, mut commands: Commands) {
    commands.remove_resource::<Joining>();
}

/// Takes a join on: connected, it asks to come in, and let in, it goes to
/// the game's lobby; otherwise it says why not.
#[allow(clippy::too_many_arguments)]
fn join(
    mut commands: Commands,
    joining: Option<ResMut<Joining>>,
    words: Res<Words>,
    confirm: Res<confirm::Words>,
    nickname: Res<Nickname>,
    data: Res<Data>,
    mut shown: Query<&mut Text, With<JoiningText>>,
    mut next: ResMut<NextState<Screen>>,
) {
    let Some(mut joining) = joining else {
        return;
    };
    let left = JOIN_TIMEOUT.saturating_sub(joining.started.elapsed().as_secs());
    for mut text in &mut shown {
        let now = filled(&words.timeout, &[&left.to_string()]);
        text.set_if_neq(Text(now));
    }
    let fail = |commands: &mut Commands, joining: &Joining, words: String| {
        commands.entity(joining.shown).try_despawn();
        commands.remove_resource::<Joining>();
        notice(commands, &confirm, words);
    };
    if left == 0 || joining.reachable.is_none() {
        fail(&mut commands, &joining, words.connect_failed.clone());
        return;
    }
    match std::mem::replace(&mut joining.step, Step::Between) {
        Step::Connecting(mut dialling) => match dialling.dialled() {
            None => joining.step = Step::Connecting(dialling),
            Some(Ok(mut link)) => {
                let password = joining.password.clone();
                let (name, install) = (nickname.0.clone(), data.0.install());
                match tghost::enter_lobby(&mut link, name, password, install) {
                    Ok(()) => joining.step = Step::Asking(Box::new(link)),
                    Err(_) => fail(&mut commands, &joining, words.connect_failed.clone()),
                }
            }
            _ => fail(&mut commands, &joining, words.connect_failed.clone()),
        },
        Step::Asking(link) => match Entry::entered(link) {
            Ok(Err(link)) => joining.step = Step::Asking(link),
            Ok(Ok(entry)) => {
                commands.entity(joining.shown).try_despawn();
                commands.insert_resource(Staged {
                    entry,
                    at: Some(joining.at.to_string()),
                });
                if let Some(reachable) = joining.reachable.take() {
                    commands.insert_resource(reachable);
                }
                commands.remove_resource::<Joining>();
                next.set(Screen::Lobby);
            }
            Err(NotJoined::Refused(Refusal::Password)) => {
                commands.entity(joining.shown).try_despawn();
                let wrong = !joining.password.is_empty();
                ask_password(
                    &mut commands,
                    &words,
                    &confirm,
                    joining.name.clone(),
                    joining.at,
                    wrong,
                );
                commands.remove_resource::<Joining>();
            }
            Err(NotJoined::Refused(refusal)) => {
                fail(&mut commands, &joining, words.refused(refusal))
            }
            Err(_) => fail(&mut commands, &joining, words.connect_failed.clone()),
        },
        Step::Between => {}
    }
}

/// The game a password is asked for.
#[derive(Component)]
struct PasswordFor(String, SocketAddr);

fn ask_password(
    commands: &mut Commands,
    words: &Words,
    confirm: &confirm::Words,
    name: String,
    at: SocketAddr,
    wrong: bool,
) {
    let question = match wrong {
        true => words.wrong_password.clone(),
        false => words.password.clone(),
    };
    let asked = confirm::ask(commands, Screen::Lan, question);
    let masked = Field {
        masked: true,
        ..Field::new("", LONGEST)
    };
    let id = commands
        .spawn((
            ChildOf(asked.dialog()),
            field(masked, percent(100)),
            FieldOf::Password,
            PasswordFor(name, at),
        ))
        .observe(enter_password)
        .id();
    commands.insert_resource(crate::fields::Focused(Some(id)));
    confirm::offer(
        commands,
        asked,
        confirm.ok.clone(),
        "lan.password.ok",
        try_password,
    );
    confirm::offer(
        commands,
        asked,
        confirm.cancel(),
        "lan.password.cancel",
        confirm::nothing,
    );
}

fn enter_password(
    entered: On<Entered>,
    mut commands: Commands,
    fields: Query<(&Field, &PasswordFor)>,
    questions: Query<Entity, With<confirm::Question>>,
    words: Res<Words>,
) {
    let Ok((field, PasswordFor(name, at))) = fields.get(entered.entity) else {
        return;
    };
    confirm::take_down(&mut commands, &questions);
    start_join(&mut commands, &words, name.clone(), *at, field.text.clone());
}

fn try_password(
    _: On<Activate>,
    mut commands: Commands,
    fields: Query<(&Field, &PasswordFor)>,
    words: Res<Words>,
) {
    let Some((field, PasswordFor(name, at))) = fields.iter().next() else {
        return;
    };
    start_join(&mut commands, &words, name.clone(), *at, field.text.clone());
}

fn open_join_direct(
    _: On<Activate>,
    mut commands: Commands,
    made: Res<Made>,
    confirm: Res<confirm::Words>,
) {
    let asked = confirm::ask(&mut commands, Screen::Lan, "Join Direct");
    let dialog = asked.dialog();
    for (words, typed, which, longest) in [
        (
            "IP Address",
            made.address.clone(),
            FieldOf::Address,
            LONGEST,
        ),
        ("Port", made.port.clone(), FieldOf::Port, 5),
    ] {
        commands.spawn((ChildOf(dialog), label(words, Font::Body, Ink::Muted)));
        let typing = Field {
            digits: matches!(which, FieldOf::Port),
            ..Field::new(typed, longest)
        };
        commands
            .spawn((ChildOf(dialog), field(typing, percent(100)), which))
            .observe(|_: On<Entered>, mut commands: Commands| {
                commands.run_system_cached(join_direct)
            });
    }
    confirm::offer(
        &mut commands,
        asked,
        "Join".into(),
        "lan.join-direct.join",
        |_: On<Activate>, mut commands: Commands| {
            commands.run_system_cached(join_direct);
        },
    );
    confirm::offer(
        &mut commands,
        asked,
        confirm.cancel(),
        "lan.join-direct.cancel",
        confirm::nothing,
    );
}

/// What's typed in the dialog's `which` field, if it has one.
fn typed(fields: &Query<(&Field, &FieldOf)>, which: FieldOf) -> String {
    let found = fields.iter().find(|(_, f)| **f == which);
    found.map(|(f, _)| f.text.clone()).unwrap_or_default()
}

/// Joins the address typed in the Join Direct box, remembering it.
fn join_direct(
    mut commands: Commands,
    fields: Query<(&Field, &FieldOf)>,
    questions: Query<Entity, With<confirm::Question>>,
    mut made: ResMut<Made>,
    words: Res<Words>,
    confirm: Res<confirm::Words>,
    joining: Option<Res<Joining>>,
) {
    if joining.is_some() {
        return;
    }
    let address = typed(&fields, FieldOf::Address).trim().to_string();
    let port = typed(&fields, FieldOf::Port).trim().to_string();
    if address.is_empty() {
        return;
    }
    confirm::take_down(&mut commands, &questions);
    made.address.clone_from(&address);
    made.port.clone_from(&port);
    let port: u16 = port.parse().unwrap_or(PORT);
    let resolved = (address.as_str(), port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.find(SocketAddr::is_ipv4));
    match resolved {
        Some(at) => start_join(&mut commands, &words, address, at, String::new()),
        None => notice(
            &mut commands,
            &confirm,
            filled(&words.unresolved, &[&address]),
        ),
    }
}

fn open_create(
    _: On<Activate>,
    mut commands: Commands,
    made: Res<Made>,
    words: Res<Words>,
    nickname: Res<Nickname>,
    confirm: Res<confirm::Words>,
) {
    let asked = confirm::ask(&mut commands, Screen::Lan, "Create Game");
    let name = made
        .name
        .clone()
        .unwrap_or_else(|| filled(&words.default_name, &[&nickname.0]));
    let choosing = Choosing {
        most: made.most,
        observers: made.observers,
    };
    let typed = (name, made.password.clone());
    options(
        &mut commands,
        asked.dialog(),
        "lan.create",
        typed,
        &choosing,
    );
    commands.insert_resource(choosing);
    confirm::offer(
        &mut commands,
        asked,
        "Create".into(),
        "lan.create.create",
        |_: On<Activate>, mut commands: Commands| {
            commands.run_system_cached(create);
        },
    );
    confirm::offer(
        &mut commands,
        asked,
        confirm.cancel(),
        "lan.create.cancel",
        confirm::nothing,
    );
}

/// The most players and observers setting a game's options dialog has
/// chosen, until it closes.
#[derive(Resource, Clone, Copy)]
struct Choosing {
    most: usize,
    observers: bool,
}

/// Fills `dialog` with a game's options, as creating it or its Game
/// Settings offer them: its name and password `typed`, the password shown
/// as typed, and the most players and observers `choosing` has, each
/// button's id after `id`.
fn options(
    commands: &mut Commands,
    dialog: Entity,
    id: &str,
    (name, password): (String, String),
    choosing: &Choosing,
) {
    for (words, typed, which) in [
        ("Game Name", name, FieldOf::Name),
        ("Password", password, FieldOf::Password),
    ] {
        commands.spawn((ChildOf(dialog), label(words, Font::Body, Ink::Muted)));
        commands.spawn((
            ChildOf(dialog),
            field(Field::new(typed, LONGEST), percent(100)),
            which,
        ));
    }
    let most = commands
        .spawn((
            ChildOf(dialog),
            Node {
                column_gap: px(12),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((ChildOf(most), label("Max Players", Font::Body, Ink::Muted)));
    commands.spawn_button(
        most,
        "<",
        Font::Body,
        format!("{id}.fewer"),
        |_: On<Activate>, mut c: ResMut<Choosing>| c.most = (c.most - 1).max(FEWEST),
    );
    commands.spawn((
        ChildOf(most),
        MostShown,
        text(choosing.most.to_string(), Font::Body),
    ));
    commands.spawn_button(
        most,
        ">",
        Font::Body,
        format!("{id}.more"),
        |_: On<Activate>, mut c: ResMut<Choosing>| c.most = (c.most + 1).min(MOST),
    );
    commands
        .spawn((
            ChildOf(dialog),
            ui::checkbox(Node::default(), "Observers", Font::Body),
            ObserversShown,
            called(format!("{id}.observers")),
        ))
        .insert(ui::Chosen(choosing.observers))
        .observe(|_: On<Activate>, mut c: ResMut<Choosing>| c.observers = !c.observers);
}

/// Shows an options dialog's choices as they stand.
fn show_choosing(
    choosing: Res<Choosing>,
    mut most: Query<&mut Text, With<MostShown>>,
    mut observers: Query<&mut ui::Chosen, With<ObserversShown>>,
) {
    for mut text in &mut most {
        text.0 = choosing.most.to_string();
    }
    for mut chosen in &mut observers {
        chosen.0 = choosing.observers;
    }
}

/// What Game Settings says.
struct SettingsWords {
    title: String,
    ok: String,
    cancel: String,
}

/// Opens the game's settings for whoever runs its host, filled from the
/// game as it is now.
pub(crate) fn open_settings(
    _: On<Activate>,
    mut commands: Commands,
    staged: Option<Res<Staged>>,
    hosting: Option<Res<Hosting>>,
    words: Res<Words>,
) {
    let (Some(staged), Some(hosting)) = (staged, hosting) else {
        return;
    };
    let Some(lobby) = hosting.lobby.as_ref() else {
        return;
    };
    if !staged.hosting() {
        return;
    }
    let staging = lobby.staging();
    let asked = confirm::ask(&mut commands, Screen::Lobby, words.settings.title.clone());
    let dialog = asked.dialog();
    let choosing = Choosing {
        most: staging.most,
        observers: staging.observers,
    };
    let typed = (staging.name.clone(), lobby.password().to_string());
    options(&mut commands, dialog, "lobby.settings", typed, &choosing);
    commands.spawn((
        ChildOf(dialog),
        label(format!("Port {}", hosting.port), Font::Body, Ink::Muted),
    ));
    commands.insert_resource(choosing);
    confirm::offer(
        &mut commands,
        asked,
        words.settings.ok.clone(),
        "lobby.settings.ok",
        |_: On<Activate>, mut commands: Commands| {
            commands.run_system_cached(change_settings);
        },
    );
    confirm::offer(
        &mut commands,
        asked,
        words.settings.cancel.clone(),
        "lobby.settings.cancel",
        confirm::nothing,
    );
}

/// Asks for the game's settings as its dialog has them, keeping all but
/// the name for the next game created.
fn change_settings(
    fields: Query<(&Field, &FieldOf)>,
    choosing: Res<Choosing>,
    staged: Option<ResMut<Staged>>,
    mut made: ResMut<Made>,
) {
    let Some(mut staged) = staged else {
        return;
    };
    let password = typed(&fields, FieldOf::Password);
    for choice in [
        tghost::Choice::GameName(typed(&fields, FieldOf::Name)),
        tghost::Choice::Password(password.clone()),
        tghost::Choice::Most(choosing.most),
        tghost::Choice::Observers(choosing.observers),
    ] {
        staged.choose(choice);
    }
    made.password = password;
    made.most = choosing.most;
    made.observers = choosing.observers;
}

/// Hosts a game as the create dialog has it, taking the person to its
/// lobby as its host.
#[allow(clippy::too_many_arguments)]
fn create(
    mut commands: Commands,
    fields: Query<(&Field, &FieldOf)>,
    mut made: ResMut<Made>,
    choosing: Res<Choosing>,
    words: Res<Words>,
    confirm: Res<confirm::Words>,
    nickname: Res<Nickname>,
    (data, user): (Res<Data>, Res<crate::saves::game_menu::UserFolder>),
    launches: Res<crate::last_launch::Launches>,
    mut next: ResMut<NextState<Screen>>,
) {
    made.most = choosing.most;
    made.observers = choosing.observers;
    let default_name = filled(&words.default_name, &[&nickname.0]);
    let name = typed(&fields, FieldOf::Name);
    let name = match name.trim() {
        "" => default_name.clone(),
        name => name.to_string(),
    };
    made.name = (name != default_name).then(|| name.clone());
    made.password = typed(&fields, FieldOf::Password);
    let Some((listener, port)) = listen() else {
        let bind = "Unable to bind to port %d";
        notice(&mut commands, &confirm, filled(bind, &[&PORT.to_string()]));
        return;
    };
    let start = launches.start(&data, true).unwrap_or_else(|| {
        let map = crate::lobby::first_scenario(&data).unwrap_or_default();
        let (preset, _) = crate::lobby::opening(&data, &map, None);
        crate::last_launch::Start {
            map,
            random: None,
            rules: Default::default(),
            preset,
        }
    });
    let sides = crate::lobby::taken_sides(&data, &start);
    let staging = Staging {
        name,
        most: made.most,
        observers: made.observers,
        map: start.map,
        random: start.random,
        preset: start.preset,
        rules: start.rules,
        slots: tghost::Slots::left_open(&sides),
        sides,
        ..default()
    };
    let mut lobby: Lobby<Line> = Lobby::new(staging, made.password.clone());
    lobby.name_by(tghost::Naming::of(&data.0.strings(), &Default::default()));
    let install = data.0.install();
    let version = install.version.clone();
    lobby.installed(install);
    lobby.files_from(crate::staging::files(&data, user.0.clone()));
    let (ours, theirs) = tghost::pair();
    if lobby
        .admit(Box::new(ours) as Line, &nickname.0, "")
        .is_err()
    {
        return;
    }
    let mut entry = match Entry::entered(Box::new(theirs) as Line) {
        Ok(Ok(entry)) => entry,
        _ => return,
    };
    // Heard before the lobby is laid out, so it shows the host's buttons.
    if entry.listen().is_err() {
        return;
    }
    let staging = lobby.staging();
    let map = (staging.map.clone(), staging.random.clone());
    let facts = MapFacts::of(&data.0, &map);
    let mut hosting = Hosting {
        listener,
        lobby: None,
        launched: None,
        advertiser: None,
        port,
        version,
        language: data.0.language(),
        map: Some((map, facts)),
        launch: false,
    };
    hosting.advertiser = Advertiser::new(advert(&hosting, lobby.staging()))
        .inspect_err(|e| warn!("the game can't be found on the network: {e}"))
        .ok();
    hosting.lobby = Some(lobby);
    commands.insert_resource(hosting);
    commands.insert_resource(Staged { entry, at: None });
    next.set(Screen::Lobby);
}

/// Listens for joins on the first free port from [`PORT`].
fn listen() -> Option<(tgnet::quic::Listener, u16)> {
    (PORT..PORT + PORTS_TRIED).find_map(|port| {
        let at = SocketAddr::from(([0, 0, 0, 0], port));
        tgnet::quic::listen(at).ok().map(|l| (l, port))
    })
}

/// What a host says of its game when searched for.
fn advert(hosting: &Hosting, staging: &Staging) -> Advert {
    let facts = hosting.map.as_ref().map(|(_, f)| f);
    let mut rules = staging.rules.clone();
    if let Some(facts) = facts {
        rules.retain(|id, _| !facts.fixed.contains(id));
    }
    Advert {
        name: staging.name.clone(),
        people: staging.guests.len() as u32,
        most: staging.most as u32,
        locked: staging.locked,
        map: staging.map.clone(),
        protocol: tghost::protocol::PROTOCOL,
        version: hosting.version.clone(),
        playing: false,
        port: hosting.port,
        size: facts.and_then(|f| f.size),
        teams: facts.map_or_else(Vec::new, |f| staging.preset.teams(&f.players)),
        seconds: 0,
        language: hosting.language.clone(),
        observers: staging.observers,
        rules,
        players: staging.guests.iter().map(|g| g.name.clone()).collect(),
    }
}

/// Runs the game hosted here: lets people in to its lobby and hears from
/// them there until it launches, refusing them after, and answers
/// searches for it.
fn host(mut hosting: ResMut<Hosting>, data: Res<Data>, sim: Option<Res<crate::Sim>>) {
    let hosting = &mut *hosting;
    while let Some(link) = hosting.listener.accept() {
        let mut link: Line = Box::new(link);
        match hosting.lobby.as_mut() {
            Some(lobby) => lobby.greet(link),
            None => tghost::refuse(&mut link, Refusal::Begun),
        }
    }
    if let Some(lobby) = hosting.lobby.as_mut() {
        lobby.seat();
        hosting.launch |= lobby.turn();
    }
    if hosting.advertiser.is_none() {
        return;
    }
    match &hosting.lobby {
        Some(lobby) => {
            let staging = lobby.staging();
            let map = (staging.map.clone(), staging.random.clone());
            if hosting.map.as_ref().is_none_or(|(had, _)| *had != map) {
                let facts = MapFacts::of(&data.0, &map);
                hosting.map = Some((map, facts));
            }
            let advert = advert(hosting, lobby.staging());
            if let Some(advertiser) = hosting.advertiser.as_mut() {
                advertiser.advertise(advert);
            }
        }
        None => {
            let seconds = sim.map_or(0, |s| s.0.time as u64);
            if let Some(advertiser) = hosting.advertiser.as_mut() {
                advertiser.playing(seconds);
            }
        }
    }
    if let Some(advertiser) = hosting.advertiser.as_mut() {
        advertiser.answer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::Lan;

    #[test]
    fn the_boxes_start_as_kept_passing_over_what_makes_no_sense() {
        let mut made = Made::default();
        made.take(&Lan {
            game_name: Some("Tank Rush".into()),
            password: Some("sesame".into()),
            most_players: Some(40),
            observers: Some(false),
            join_address: Some("192.168.1.9".into()),
            join_port: Some("7291".into()),
        });
        assert_eq!(made.name.as_deref(), Some("Tank Rush"));
        assert_eq!((made.password.as_str(), made.most), ("sesame", MOST));
        assert!(!made.observers);
        assert_eq!(
            (made.address.as_str(), made.port.as_str()),
            ("192.168.1.9", "7291")
        );
        // A port that's no port leaves the one before.
        for port in ["99999", "+7292", "0", "port"] {
            made.take(&Lan {
                join_port: Some(port.into()),
                ..Lan::default()
            });
            assert_eq!(made.port, "7291");
        }
    }

    #[test]
    fn a_default_name_is_kept_empty_and_follows_the_nickname() {
        let made = Made::default();
        assert_eq!(made.kept().game_name.as_deref(), Some(""));
        let mut again = Made {
            name: Some("Old".into()),
            ..Made::default()
        };
        again.take(&made.kept());
        assert_eq!(again.name, None);
        assert_eq!(again.port, PORT.to_string());
    }

    /// Shows the browser's games as a build of release 1.0 would.
    fn show(
        mut commands: Commands,
        browser: Res<Browser>,
        list: Single<(Entity, Option<&Children>), With<GameList>>,
        mut rows: Rows,
        mut parts: Parts,
        look: Res<crate::connection::Look>,
    ) {
        let (list, children) = *list;
        let shown = Shown {
            browser: &browser,
            look: &look,
            version: "1.0",
        };
        show_rows(&mut commands, shown, list, children, &mut rows, &mut parts);
    }

    fn found(port: u16, name: &str, people: u32) -> Found {
        Found {
            at: SocketAddr::from(([192, 168, 1, 9], port)),
            advert: Advert {
                name: name.into(),
                people,
                most: 8,
                locked: false,
                map: "(2v2)Berlin".into(),
                protocol: tghost::protocol::PROTOCOL,
                version: "1.0".into(),
                playing: false,
                port,
                size: None,
                teams: vec![],
                seconds: 0,
                language: String::new(),
                observers: false,
                rules: Default::default(),
                players: vec![],
            },
            ping: Duration::from_millis(20),
        }
    }

    /// The rows listed, by the entity and words of each.
    fn listed(app: &mut App) -> Vec<(Entity, String, Vec<String>)> {
        let world = app.world_mut();
        let list = world
            .query_filtered::<&Children, With<GameList>>()
            .single(world)
            .map_or(vec![], |c| c.to_vec());
        list.into_iter()
            .map(|row| {
                let id = world.get::<ButtonId>(row).unwrap().0.clone();
                let words = world
                    .get::<RowParts>(row)
                    .unwrap()
                    .cells
                    .map(|c| world.get::<Text>(c).unwrap().0.clone());
                (row, id, words.to_vec())
            })
            .collect()
    }

    #[test]
    fn a_game_keeps_its_row_as_it_answers_again() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Browser>()
            .init_resource::<crate::connection::Look>()
            .add_systems(Update, show.run_if(resource_changed::<Browser>));
        app.world_mut().spawn(GameList);
        app.world_mut()
            .resource_mut::<Browser>()
            .games
            .push(found(7290, "Tank Rush", 1));
        app.update();
        let [(row, id, words)] = listed(&mut app).try_into().unwrap();
        assert_eq!(id, "lan.game.tank-rush");
        assert_eq!(words[2], "1/8");

        // Its answer to the next search changes the row, not replaces it,
        // and a new game is listed after it.
        app.world_mut().resource_mut::<Browser>().games[0] = found(7290, "Tank Rush", 2);
        app.world_mut()
            .resource_mut::<Browser>()
            .games
            .push(found(7291, "Blitz", 1));
        app.update();
        let [first, second] = listed(&mut app).try_into().unwrap();
        assert_eq!(
            first,
            (row, id, vec!["".into(), "Tank Rush".into(), "2/8".into()])
        );
        assert_eq!(second.1, "lan.game.blitz");

        // A game that goes takes only its own row.
        app.world_mut().resource_mut::<Browser>().games.remove(0);
        app.update();
        let [only] = listed(&mut app).try_into().unwrap();
        assert_eq!(only.0, second.0);
        assert!(app.world().get_entity(row).is_err());
    }
}
