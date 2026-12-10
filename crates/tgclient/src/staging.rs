//! What the lobby has for a game between machines on top of what it has
//! for one played alone: the game's name and how full it is, Ready for
//! those who joined and Launch for its host, the log of what's said and
//! told, and launching when the host's countdown runs out.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use tghost::{Choice, NotJoined, Refusal, Told};

use crate::fields::{Entered, Field, Focused, field};
use crate::lan::{Hosting, Notice, Staged};
use crate::loading::{HostedAt, Pending};
use crate::lobby::Lobby;
use crate::messages::filled;
use crate::ui::{
    self, Chosen, Font, Ink, SpawnButton, Surface, called, label, panel, text, toggle,
};
use crate::{Data, Screen, confirm};

/// The most lines the log keeps.
const KEPT: usize = 200;

/// The most characters a line of chat takes, as the lobby's edit box.
const SAID_LONGEST: usize = 512;

pub struct StagingPlugin;

impl Plugin for StagingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Log>()
            .init_resource::<Reported>()
            .init_resource::<Chatting>()
            .add_systems(OnEnter(Screen::Lobby), clear_log)
            .add_systems(
                Update,
                // Each checks for itself, since what runs between them, the
                // console's clicks among it, can leave the game.
                (launch_hosted, follow, show_controls, show_log, show_people)
                    .chain()
                    .distributive_run_if(in_state(Screen::Lobby))
                    .distributive_run_if(resource_exists::<Staged>),
            )
            .add_systems(
                Update,
                crate::handover::hand_lobby_over
                    .before(follow)
                    .run_if(in_state(Screen::Lobby))
                    .run_if(resource_exists::<crate::handover::LobbyHandover>)
                    .run_if(resource_exists::<crate::handover::Reachable>),
            );
    }
}

/// What the lobby says, as the game's data has it.
#[derive(Resource)]
pub struct Words {
    joined: String,
    renamed: String,
    quit: String,
    kicked: String,
    asked_host: String,
    asked: String,
    counting: String,
    aborted: String,
    counting_refused: String,
    name_refused: String,
    password_refused: String,
    most_refused: String,
    observers_refused: String,
    refused: String,
    side_refused: String,
    ready_refused: String,
    said: String,
    team_said: String,
    whispered: String,
    whispering: String,
    unsent: String,
    players: String,
    exit: String,
    lost: String,
    new_host: String,
    not_public: String,
}

impl Words {
    pub fn of(strings: &tgdata::Strings) -> Self {
        let said = ui::said(strings);
        Words {
            joined: said("networking_player_joined|s", "%s has joined the game"),
            renamed: said("networking_player_changed_name|ss", "%s changed name to %s"),
            quit: said("networking_player_quit|s", "Player %s quit the game"),
            kicked: said(
                "networking_player_kicked|s",
                "Player %s was kicked from the game",
            ),
            asked_host: said(
                "host_requested_players_ready",
                "Requesting that all players become ready.",
            ),
            asked: said(
                "host_requested_players_ready_client_is_ready",
                "Host has requested that all players become ready.",
            ),
            counting: said("launch_countdown_begin", "Beginning Launch Countdown"),
            aborted: said("launch_countdown_abort", "Launch Countdown Aborted"),
            counting_refused: said(
                "session_order_rejected_currently_counting_down",
                "Cannot issue command while launch is counting down",
            ),
            refused: said("session_order_failed", "Session Order Failed"),
            side_refused: said("set_player_side_failed", "Set Player Side Failed"),
            ready_refused: said("set_player_ready_failed", "Set Player Ready Failed"),
            name_refused: said("set_game_name_failed", "Set Game Name Failed"),
            password_refused: said("set_game_password_failed", "Set Game Password Failed"),
            most_refused: said("set_max_players_failed", "Set Max Players Failed"),
            observers_refused: said("set_allow_observers_failed", "Set Allow Observers Failed"),
            said: said("public_chat|ss", "%s: %s"),
            team_said: said("team_chat|ss", "%s: %s"),
            whispered: said("private_chat|ss", "%s: %s"),
            whispering: said("ui_lobby_whispering_to|ss", "Whispering to %s: %s"),
            unsent: said(
                "ui_lobby_whisper_msg_unsent_format|s",
                "Message unsent.  Please select players to whisper to: %s",
            ),
            players: said("staging_players_label|dd", "%d/%d Players"),
            exit: said("ui_staging_confirm_exit", "Exit Staging?"),
            lost: said("ui_lobby_connect_failed", "Connection to game failed"),
            new_host: said("networking_new_host|s", "%s has taken over as host."),
            not_public: said(
                "staging_not_original_host",
                "Since the original host has left, the game is no longer public.  Please host a new game to enable players to join.",
            ),
        }
    }
}

words_default!(Words);

/// The lines the lobby has shown, oldest first.
#[derive(Resource, Default)]
struct Log(Vec<String>);

/// Where the lobby's multiplayer controls go, and its log.
#[derive(Component)]
pub(crate) struct Controls;
#[derive(Component)]
pub(crate) struct LogPanel;
#[derive(Component)]
struct LogLines;
/// The box lines are typed in to say.
#[derive(Component)]
pub(crate) struct ChatBox;
#[derive(Component)]
struct People;

/// Who what's typed goes to: everyone, the person's team, or those picked
/// from the list of people, by what the host knows each as.
#[derive(Resource, Default, Clone, PartialEq)]
pub(crate) struct Chatting {
    to: Talk,
    picked: std::collections::BTreeSet<u32>,
}

#[derive(Component, Clone, Copy, Default, PartialEq, Debug)]
enum Talk {
    #[default]
    All,
    Whisper,
    Team,
}

impl Talk {
    const ALL: [Talk; 3] = [Talk::All, Talk::Whisper, Talk::Team];

    fn name(self) -> &'static str {
        match self {
            Talk::All => "All",
            Talk::Whisper => "Whisper",
            Talk::Team => "Team",
        }
    }
}

/// A button in the list of people, picking the person at this client to
/// whisper to or not.
#[derive(Component)]
struct Pick(u32);

/// The host of a match launched here, waiting for the game's own end to
/// hear that it has been.
#[derive(Resource)]
pub(crate) struct Launched(pub(crate) Box<tghost::Host<crate::orders::Line>>);

/// The map this machine last told the lobby about, and whether it had it.
#[derive(Resource, Default)]
struct Reported(Option<(String, bool)>);

fn clear_log(mut log: ResMut<Log>, mut reported: ResMut<Reported>, mut chatting: ResMut<Chatting>) {
    log.0.clear();
    reported.0 = None;
    *chatting = Chatting::default();
}

/// Lays out the log and the box to chat in, in `panel`.
pub(crate) fn spawn_log(commands: &mut Commands, parent: Entity) {
    let log = commands
        .spawn((
            ChildOf(parent),
            LogPanel,
            panel(
                Surface::Panel,
                Node {
                    height: px(220),
                    flex_shrink: 0.0,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(12)),
                    row_gap: px(6),
                    ..default()
                },
            ),
        ))
        .id();
    // The log and the box to chat in, with the people beside them.
    commands.entity(log).entry::<Node>().and_modify(|mut node| {
        node.flex_direction = FlexDirection::Row;
        node.column_gap = px(12);
    });
    let side = |grow: f32| Node {
        flex_grow: grow,
        flex_direction: FlexDirection::Column,
        row_gap: px(6),
        ..default()
    };
    let panel = log;
    let log = commands.spawn((ChildOf(panel), side(1.0))).id();
    let people = commands.spawn((ChildOf(panel), side(0.0))).id();
    let talk = commands
        .spawn((
            ChildOf(people),
            Node {
                column_gap: px(4),
                ..default()
            },
        ))
        .id();
    for to in Talk::ALL {
        commands
            .spawn((
                ChildOf(talk),
                toggle(to.name(), Font::Body),
                called(format!("lobby.chat.{}", to.name().to_lowercase())),
                to,
            ))
            .observe(move |_: On<Activate>, mut chatting: ResMut<Chatting>| {
                chatting.to = to;
            });
    }
    commands.spawn((
        ChildOf(people),
        People,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            overflow: Overflow::clip(),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(log),
        LogLines,
        Node {
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::End,
            overflow: Overflow::clip(),
            ..default()
        },
    ));
    let row = commands
        .spawn((
            ChildOf(log),
            Node {
                column_gap: px(8),
                ..default()
            },
        ))
        .id();
    commands
        .spawn((
            ChildOf(row),
            ChatBox,
            field(Field::new("", SAID_LONGEST), percent(100)),
            called("lobby.chat"),
        ))
        .observe(send_entered);
    commands.spawn_button(row, "Send", Font::Body, "lobby.send", send_pressed);
}

/// What saying something needs besides the box it's typed in.
#[derive(bevy::ecs::system::SystemParam)]
struct Saying<'w> {
    staged: ResMut<'w, Staged>,
    chatting: Res<'w, Chatting>,
    log: ResMut<'w, Log>,
    words: Res<'w, Words>,
}

fn send_entered(entered: On<Entered>, mut boxes: Query<&mut Field, With<ChatBox>>, saying: Saying) {
    if let Ok(mut field) = boxes.get_mut(entered.entity) {
        say(&mut field, saying);
    }
}

fn send_pressed(_: On<Activate>, mut boxes: Query<&mut Field, With<ChatBox>>, saying: Saying) {
    if let Some(mut field) = boxes.iter_mut().next() {
        say(&mut field, saying);
    }
}

/// Sends what's typed to those [`Chatting`] has it for. A whisper is shown
/// here as it's sent, or, with nobody to whisper to, not sent.
fn say(field: &mut Field, mut saying: Saying) {
    let words = std::mem::take(&mut field.text);
    if words.trim().is_empty() {
        return;
    }
    let staging = saying.staged.entry.staging();
    let me = saying.staged.entry.me();
    let (to, line) = match addressed(&saying.chatting, &staging.guests, me, &words, &saying.words) {
        Ok(addressed) => addressed,
        Err(unsent) => {
            saying.log.0.push(unsent);
            return;
        }
    };
    saying.log.0.extend(line);
    // A host that's gone is found so as the lobby next hears from it.
    let _ = saying.staged.entry.say_to(to, words);
}

/// Who `words` typed by the person at `me` go to, as `chatting` has it,
/// with the line shown here as they're sent, if any; or the line saying
/// they weren't, a whisper with none of `guests` picked to hear it.
fn addressed(
    chatting: &Chatting,
    guests: &[tghost::Guest],
    me: u32,
    words: &str,
    said: &Words,
) -> Result<(tghost::Hearers, Option<String>), String> {
    let picked: Vec<&tghost::Guest> = (guests.iter())
        .filter(|g| g.client != me && chatting.picked.contains(&g.client))
        .collect();
    match chatting.to {
        Talk::All => Ok((tghost::Hearers::All, None)),
        Talk::Team => Ok((tghost::Hearers::Team, None)),
        Talk::Whisper if picked.is_empty() => Err(filled(&said.unsent, &[words])),
        Talk::Whisper => {
            let names: Vec<&str> = picked.iter().map(|g| g.name.as_str()).collect();
            let line = filled(&said.whispering, &[&names.join(", "), words]);
            let clients = picked.iter().map(|g| g.client).collect();
            Ok((tghost::Hearers::People(clients), Some(line)))
        }
    }
}

/// A button having the next line typed go to the person at this client
/// alone.
#[derive(Component)]
pub(crate) struct WhisperTo(pub(crate) u32);

/// Has the next line typed go to the person a [`WhisperTo`] names, ready
/// to type it.
pub(crate) fn whisper_to(
    activate: On<Activate>,
    buttons: Query<&WhisperTo>,
    mut chatting: ResMut<Chatting>,
    boxes: Query<Entity, With<ChatBox>>,
    mut focused: ResMut<Focused>,
) {
    if let Ok(WhisperTo(client)) = buttons.get(activate.entity) {
        chatting.to = Talk::Whisper;
        chatting.picked = [*client].into();
        focused.0 = boxes.iter().next();
    }
}

/// Whether the person at `me`, on side `side`, hears `said`, as the
/// lobby's team setup puts the sides in teams.
fn hears(lobby: &Lobby, said: &tghost::protocol::Said, me: u32, side: Option<u32>) -> bool {
    match &said.to {
        tghost::Hearers::All => true,
        tghost::Hearers::Team => lobby.hears_team(said.from, side),
        tghost::Hearers::People(people) => people.contains(&me),
    }
}

/// The list the people are in, which each visit to the lobby makes anew,
/// the people listed, by name and client, and who what's typed goes to.
type PeopleShown = (Entity, Vec<(String, u32)>, Chatting);

/// Lists the people in the game but the one here, by name, each to pick
/// to whisper to, and marks who what's typed goes to.
fn show_people(
    mut commands: Commands,
    staged: Res<Staged>,
    chatting: Res<Chatting>,
    list: Single<Entity, With<People>>,
    mut talks: Query<(&Talk, &mut Chosen)>,
    mut shown: Local<Option<PeopleShown>>,
) {
    let me = staged.entry.me();
    let mut people: Vec<(String, u32)> = (staged.entry.staging().guests.iter())
        .filter(|g| g.client != me)
        .map(|g| (g.name.clone(), g.client))
        .collect();
    people.sort();
    for (to, mut chosen) in &mut talks {
        chosen.set_if_neq(Chosen(*to == chatting.to));
    }
    let list = *list;
    let now = Some((list, people, chatting.clone()));
    if *shown == now {
        return;
    }
    *shown = now;
    commands.entity(list).despawn_children();
    let Some((_, people, _)) = shown.as_ref() else {
        return;
    };
    for (name, client) in people {
        commands
            .spawn((
                ChildOf(list),
                toggle(name.clone(), Font::Body),
                called(format!("lobby.chat.person.{}", ui::slug(name))),
                Pick(*client),
            ))
            .insert(Chosen(chatting.picked.contains(client)))
            .observe(pick);
    }
}

/// Picks a person to whisper to, or unpicks them.
fn pick(activate: On<Activate>, picks: Query<&Pick>, mut chatting: ResMut<Chatting>) {
    if let Ok(Pick(client)) = picks.get(activate.entity)
        && !chatting.picked.remove(client)
    {
        chatting.picked.insert(*client);
    }
}

/// Hears from the game's host: what it has come to, what's said and told,
/// and once it launches, the match to load; or that the game is gone.
#[allow(clippy::too_many_arguments)]
fn follow(
    mut commands: Commands,
    mut staged: ResMut<Staged>,
    mut lobby: ResMut<Lobby>,
    mut log: ResMut<Log>,
    launched: Option<Res<Launched>>,
    data: Res<Data>,
    words: Res<Words>,
    lan: Res<crate::lan::Words>,
    mut next: ResMut<NextState<Screen>>,
    mut reported: ResMut<Reported>,
    reachable: Option<Res<crate::handover::Reachable>>,
) {
    let before = staged.entry.staged();
    let heard = staged.entry.listen();
    if staged.entry.staged() != before {
        restaged(&mut staged, &mut lobby, &data, &mut reported);
    }
    log_heard(&mut staged, &lobby, &mut log, &words);
    match heard {
        Ok(None) => {}
        // Launched by a host here that was never made.
        Ok(Some(_)) if staged.at.is_none() && launched.is_none() => {
            back_to_lan(&mut commands, &mut next, words.lost.clone());
        }
        Ok(Some(welcome)) => enter_match(&mut commands, &lobby, welcome),
        Err(NotJoined::Refused(Refusal::Kicked)) => {
            back_to_lan(&mut commands, &mut next, lan.kicked.clone());
        }
        // Someone left takes over from a host that's gone.
        Err(NotJoined::Lost)
            if crate::handover::take_charge(
                &mut commands,
                &mut staged,
                reachable.as_deref(),
                &data,
            ) => {}
        Err(_) => back_to_lan(&mut commands, &mut next, words.lost.clone()),
    }
}

/// Has the lobby show what the game has come to, and tells the host
/// whether this machine has its map once the map is new to it, or once the
/// host has it otherwise: a map changed away from and back again between
/// two looks here.
fn restaged(staged: &mut Staged, lobby: &mut Lobby, data: &Data, reported: &mut Reported) {
    let staging = staged.entry.staging();
    let me = staged.entry.me();
    lobby.follow(data, staging, me);
    let map = staging.map.clone();
    let host_has = staging.guest(me).map(|g| g.holds);
    let stale = reported
        .0
        .as_ref()
        .is_none_or(|(was, holds)| *was != map || host_has.is_some_and(|h| h != *holds));
    if stale {
        let holds = crate::lobby::has_map(data, &map, staging.random.as_ref());
        staged.choose(Choice::Holds(map.clone(), holds));
        reported.0 = Some((map, holds));
    }
}

/// Logs what the host has told, what's been said for this person to hear
/// and who has gone, keeping the newest [`KEPT`] lines.
fn log_heard(staged: &mut Staged, lobby: &Lobby, log: &mut Log, words: &Words) {
    let host = staged.hosting();
    for client in staged.entry.take_succeeded() {
        let guest = staged.entry.staging().guest(client);
        let name = guest.map(|g| g.name.clone()).unwrap_or_default();
        log.0.push(filled(&words.new_host, &[&name]));
    }
    // That the game's no longer public follows the old host quitting.
    let (warned, told): (Vec<_>, Vec<_>) =
        (staged.entry.take_told().into_iter()).partition(|t| *t == Told::NotPublic);
    for told in told {
        log.0.push(told_line(told, host, words));
    }
    let me = staged.entry.me();
    let side = staged.entry.staging().guest(me).and_then(|g| g.side);
    for said in staged.entry.take_said() {
        if hears(lobby, &said, me, side) {
            log.0.push(said_line(&said, words));
        }
    }
    for gone in staged.entry.take_left() {
        let format = match gone.kicked {
            true => &words.kicked,
            false => &words.quit,
        };
        log.0.push(filled(format, &[&gone.name]));
    }
    for told in warned {
        log.0.push(told_line(told, host, words));
    }
    let kept = log.0.len().saturating_sub(KEPT);
    log.0.drain(..kept);
}

/// The line shown for what the host told, to whoever runs it or not.
fn told_line(told: Told, host: bool, words: &Words) -> String {
    match told {
        Told::Joined(name) => filled(&words.joined, &[&name]),
        Told::Renamed(was, now) => filled(&words.renamed, &[&was, &now]),
        Told::AskedReady if host => words.asked_host.clone(),
        Told::AskedReady => words.asked.clone(),
        Told::Counting => words.counting.clone(),
        Told::Count(n) => n.to_string(),
        Told::Aborted => words.aborted.clone(),
        Told::NotPublic => words.not_public.clone(),
        Told::Refused { counting: true, .. } => words.counting_refused.clone(),
        Told::Refused { choice, .. } => match choice {
            Choice::Side(_) | Choice::Shift(..) => words.side_refused.clone(),
            Choice::Ready(_) => words.ready_refused.clone(),
            Choice::GameName(_) => words.name_refused.clone(),
            Choice::Password(_) => words.password_refused.clone(),
            Choice::Most(_) => words.most_refused.clone(),
            Choice::Observers(_) => words.observers_refused.clone(),
            _ => words.refused.clone(),
        },
    }
}

/// The line shown for what someone said, as who it was for has it shown.
fn said_line(said: &tghost::protocol::Said, words: &Words) -> String {
    let format = match said.to {
        tghost::Hearers::All => &words.said,
        tghost::Hearers::Team => &words.team_said,
        tghost::Hearers::People(_) => &words.whispered,
    };
    filled(format, &[&said.name, &said.words])
}

/// Leaves the game for the LAN screen, saying `words` there.
fn back_to_lan(commands: &mut Commands, next: &mut NextState<Screen>, words: String) {
    commands.remove_resource::<Staged>();
    commands.remove_resource::<Hosting>();
    commands.remove_resource::<Launched>();
    crate::handover::forget(commands);
    commands.insert_resource(Notice(words));
    next.set(Screen::Lan);
}

/// Loads the match the host launched, titled as the lobby has it.
fn enter_match(commands: &mut Commands, lobby: &Lobby, welcome: tghost::protocol::Welcome) {
    let (title, description) = (lobby.setup(welcome.setup.seed)).map_or_else(
        || {
            (
                tgdata::map_title(&welcome.setup.map).to_string(),
                String::new(),
            )
        },
        |(_, title, description)| (title, description),
    );
    commands.queue(move |world: &mut World| {
        let Some(Staged { entry, at }) = world.remove_resource::<Staged>() else {
            return;
        };
        // Its choices were the game's, not the custom game's.
        world.remove_resource::<Lobby>();
        let at = match at {
            Some(at) => HostedAt::Elsewhere(at),
            None => match world.remove_resource::<Launched>() {
                Some(Launched(host)) => HostedAt::Here(host),
                None => return,
            },
        };
        world.insert_resource(Pending {
            title,
            description,
            pictures: None,
            person: welcome.players.first().copied(),
            from_menu: false,
            mission: false,
            back: Some(Screen::Lan),
            setup: welcome.setup.clone(),
            joined: Some((entry.into_link(), welcome, at)),
        });
        world
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Loading);
    });
}

/// Launches the game hosted here once its countdown has run out: what's
/// played is as the lobby has it, its chances drawn afresh.
fn launch_hosted(
    mut commands: Commands,
    hosting: Option<ResMut<Hosting>>,
    lobby: Res<Lobby>,
    mut launches: ResMut<crate::last_launch::Launches>,
) {
    let Some(mut hosting) = hosting.filter(|h| h.launch && h.lobby.is_some()) else {
        return;
    };
    let Some((setup, _, _)) = lobby.setup(tghost::fresh_seed()) else {
        // Nothing to play: it doesn't launch after all.
        hosting.launch = false;
        if let Some(lobby_host) = hosting.lobby.as_mut() {
            lobby_host.stop();
        }
        return;
    };
    launches.launched(&lobby, true);
    let lobby_host = hosting.lobby.take().expect("a lobby to launch");
    let host = lobby_host.launch(setup, lobby.sides());
    commands.insert_resource(Launched(Box::new(host)));
}

/// What the controls were drawn for, to draw them again only once it
/// changes.
#[derive(PartialEq)]
struct ControlsShown {
    name: String,
    people: usize,
    most: usize,
    locked: bool,
    countdown: Option<u32>,
    ready: bool,
    host: bool,
    watching: bool,
}

/// Fills the lobby's right-hand controls: the game's name and how full it
/// is, Launch or Abort for its host and Ready for the rest, and Exit.
fn show_controls(
    mut commands: Commands,
    // Gone once the game has launched.
    staged: Option<Res<Staged>>,
    words: Res<Words>,
    controls: Single<Entity, With<Controls>>,
    mut shown: Local<Option<ControlsShown>>,
) {
    let Some(staged) = staged else {
        return;
    };
    let staging = staged.entry.staging();
    let me = staging.guest(staged.entry.me());
    let host = me.is_some_and(|g| g.host);
    let ready = me.is_some_and(|g| g.ready);
    let watching = me.is_none_or(|g| g.side.is_none());
    let now = ControlsShown {
        name: staging.name.clone(),
        people: staging.guests.len(),
        most: staging.most,
        locked: staging.locked,
        countdown: staging.countdown,
        ready,
        host,
        watching,
    };
    if shown.as_ref() == Some(&now) && !staged.is_added() {
        return;
    }
    *shown = Some(now);
    let controls = *controls;
    commands.entity(controls).despawn_children();
    let lock = match staging.locked {
        true => " (password)",
        false => "",
    };
    // Clicking the game's name and how full it is opens its settings, though
    // nothing shows it can be.
    let bar = commands
        .spawn((
            ChildOf(controls),
            bevy::ui_widgets::Button,
            called("lobby.settings.bar"),
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .observe(crate::lan::open_settings)
        .id();
    commands.spawn((
        ChildOf(bar),
        text(format!("{}{lock}", staging.name), Font::Large),
    ));
    let players = filled(
        &words.players,
        &[&staging.guests.len().to_string(), &staging.most.to_string()],
    );
    commands.spawn((ChildOf(bar), label(players, Font::Body, Ink::Muted)));
    match host {
        true => {
            _ = commands.spawn_button(
                controls,
                "Game Settings",
                Font::Large,
                "lobby.settings",
                crate::lan::open_settings,
            )
        }
        false => {
            _ = commands.spawn((
                ChildOf(controls),
                ui::disabled("Game Settings", Font::Large),
            ))
        }
    }
    match host {
        true if staging.countdown.is_some() => {
            commands.spawn_button(
                controls,
                "Abort",
                Font::Large,
                "lobby.abort",
                |_: On<Activate>, mut staged: ResMut<Staged>| {
                    staged.choose(Choice::Launch(false));
                },
            );
        }
        true => {
            commands.spawn_button(
                controls,
                "Launch",
                Font::Large,
                "lobby.launch",
                |_: On<Activate>, mut staged: ResMut<Staged>| {
                    staged.choose(Choice::Launch(true));
                },
            );
        }
        false if watching => {
            commands.spawn((ChildOf(controls), ui::disabled("Ready", Font::Large)));
            return_exit(&mut commands, controls);
            return;
        }
        false => {
            commands
                .spawn((
                    ChildOf(controls),
                    ui::toggle("Ready", Font::Large),
                    called("lobby.ready"),
                ))
                .insert(ui::Chosen(ready))
                .observe(move |_: On<Activate>, mut staged: ResMut<Staged>| {
                    staged.choose(Choice::Ready(!ready));
                });
        }
    }
    return_exit(&mut commands, controls);
}

fn return_exit(commands: &mut Commands, controls: Entity) {
    commands.spawn_button(controls, "Exit", Font::Large, "lobby.exit", ask_exit);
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
        Screen::Lobby,
        words.exit.clone(),
        leave,
    );
}

/// Leaves the game for the LAN screen; a host leaving ends it for
/// everyone.
fn leave(_: On<Activate>, mut commands: Commands, mut next: ResMut<NextState<Screen>>) {
    commands.queue(|world: &mut World| {
        if let Some(Staged { entry, .. }) = world.remove_resource::<Staged>() {
            entry.leave();
        }
        world.remove_resource::<Hosting>();
        world.remove_resource::<crate::handover::LobbyHandover>();
        world.remove_resource::<crate::handover::Reachable>();
    });
    next.set(Screen::Lan);
}

/// Shows the log's lines.
fn show_log(mut commands: Commands, log: Res<Log>, lines: Single<Entity, With<LogLines>>) {
    if !log.is_changed() {
        return;
    }
    let lines = *lines;
    commands.entity(lines).despawn_children();
    let shown = log.0.len().saturating_sub(10);
    for line in &log.0[shown..] {
        commands.spawn((ChildOf(lines), label(line.clone(), Font::Body, Ink::Body)));
    }
}

/// Marks a person's slot in `row`: the host's mark on whoever runs the
/// host, a ready mark on the others with a side, how fast their link is,
/// and Kick for the host on anyone else's.
pub(crate) fn marks(
    commands: &mut Commands,
    row: Entity,
    guest: &tghost::Guest,
    hosting: bool,
    look: &crate::connection::Look,
) {
    let mark = match (guest.host, guest.side, guest.ready) {
        (true, _, _) => "Game Host",
        (false, None, _) => "",
        (false, Some(_), true) => "Ready",
        (false, Some(_), false) => "Not Ready",
    };
    let middle = Node {
        align_self: AlignSelf::Center,
        ..default()
    };
    let mark = label(mark, Font::Body, Ink::Muted);
    commands.spawn((ChildOf(row), mark, middle.clone()));
    // The host's own measure, so its own slot is always quick.
    let ping = guest.ping.unwrap_or(0);
    if let Some(glyph) = look.ping_glyph(ping) {
        commands.spawn((
            ChildOf(row),
            ImageNode::new(glyph),
            middle,
            ui::Hint(format!("Ping: {ping}")),
        ));
    }
    if hosting && !guest.host {
        let client = guest.client;
        commands.spawn_button(
            row,
            "Kick",
            Font::Body,
            format!("lobby.kick.{}", ui::slug(&guest.name)),
            move |_: On<Activate>, mut staged: ResMut<Staged>| {
                staged.choose(Choice::Kick(client));
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guest(client: u32, name: &str) -> tghost::Guest {
        tghost::Guest {
            client,
            name: name.into(),
            side: None,
            ready: false,
            host: false,
            holds: false,
            ping: None,
        }
    }

    #[test]
    fn a_whisper_goes_to_those_picked_still_here_or_not_at_all() {
        let words = Words::default();
        let guests = [guest(1, "Ann"), guest(2, "Bob"), guest(3, "Cy")];
        let whisper = |picked: &[u32]| Chatting {
            to: Talk::Whisper,
            picked: picked.iter().copied().collect(),
        };
        // Not to the one typing, nor to one who has gone.
        let (to, line) = addressed(&whisper(&[1, 2, 3, 9]), &guests, 1, "hi", &words).unwrap();
        assert_eq!(to, tghost::Hearers::People(vec![2, 3]));
        assert_eq!(line.as_deref(), Some("Whispering to Bob, Cy: hi"));
        let unsent = addressed(&whisper(&[1]), &guests, 1, "hi", &words);
        assert_eq!(
            unsent,
            Err("Message unsent.  Please select players to whisper to: hi".into())
        );
        let team = Chatting {
            to: Talk::Team,
            ..whisper(&[])
        };
        assert_eq!(
            addressed(&team, &guests, 1, "hi", &words),
            Ok((tghost::Hearers::Team, None))
        );
    }

    #[test]
    fn what_the_host_tells_reads_as_its_line() {
        let words = Words::default();
        let joined = told_line(Told::Joined("Ann".into()), false, &words);
        assert_eq!(joined, "Ann has joined the game");
        // Whoever runs the host is told it asked, the rest that it was asked.
        assert_eq!(
            told_line(Told::AskedReady, true, &words),
            "Requesting that all players become ready."
        );
        assert_eq!(
            told_line(Told::AskedReady, false, &words),
            "Host has requested that all players become ready."
        );
        // Counting down outweighs what was refused.
        let refused = |counting| Told::Refused {
            choice: Choice::Ready(true),
            counting,
        };
        assert_eq!(
            told_line(refused(true), false, &words),
            "Cannot issue command while launch is counting down"
        );
        assert_eq!(
            told_line(refused(false), false, &words),
            "Set Player Ready Failed"
        );
    }

    #[test]
    fn what_is_said_reads_as_its_line() {
        let words = Words::default();
        let said = tghost::protocol::Said {
            from: Some(0),
            name: "Ann".into(),
            words: "hi".into(),
            to: tghost::Hearers::People(vec![2]),
        };
        assert_eq!(said_line(&said, &words), "Ann: hi");
    }
}
