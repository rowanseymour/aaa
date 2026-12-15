//! A game being set up before it's launched: who's in it, the side each
//! person takes and what they're to play, the same for everyone in it.
//! Every change goes through the host, which tells everyone what the game
//! has come to, and at launch hands each person's link on to the host of
//! the match.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tgdata::{Id, Install, RuleValues};

use crate::client::{UNHEARD, ask_in, first_answer};
use crate::door::{Door, other_data, other_version};
use crate::host::worth_saying;
use crate::presets::Preset;
use crate::protocol::{
    Follow, Gone, Hearers, LONGEST_CHOSEN, Machine, Said, Seated, Standing, Status, ToClient,
    ToHost, Welcome, decode, encode,
};
use crate::sending::{Holding, Incoming, Outgoing, sendable};
use crate::slots::{Slots, chosen};
use crate::{
    Clock, Host, Link, Lost, Naming, NotJoined, Refusal, Setup, ping, refuse, typeable, unheard,
};

/// The seconds a launch counts down, unless the game's data says
/// otherwise.
pub const COUNTDOWN: u32 = 5;

/// How often everyone is told what the game has come to, changed or not,
/// so that they know the host is still there.
const TOLD: Duration = Duration::from_secs(1);

/// What a game being set up has chosen so far.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Staging {
    /// What the game is called.
    pub name: String,
    /// Whether it takes a password to come in.
    pub locked: bool,
    /// The most people it lets in, observers among them.
    pub most: usize,
    /// Whether people may come in to watch.
    pub observers: bool,
    /// The map to play, by its name in the game's data, or the saved game
    /// to carry on, by its path in the user folder.
    pub map: String,
    /// Whether `map` is a saved game.
    pub saved: bool,
    /// The random map played in place of `map`, made as the match starts.
    pub random: Option<tgmap::RandomMap>,
    /// The [sum](crate::sum) of the host's copy of `map`, which each
    /// machine checks its own against; none where it has none to send.
    pub sum: Option<u64>,
    /// The sides of the map a person may take, by player id.
    pub sides: Vec<u32>,
    /// How the map's sides are put in teams.
    pub preset: Preset,
    /// The world rules changed from their defaults.
    pub rules: RuleValues,
    /// What's chosen for each side.
    pub slots: Slots,
    /// Everyone in the game, in the order they came in.
    pub guests: Vec<Guest>,
    /// Offers to trade sides that stand, from one person to another, by
    /// what the host knows each as.
    pub offers: BTreeSet<(u32, u32)>,
    /// The seconds left before the game launches, while it counts down.
    pub countdown: Option<u32>,
}

/// A person in a game being set up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guest {
    /// What the host knows their machine as.
    pub client: u32,
    pub name: String,
    /// The side they take, by player id; none to watch.
    pub side: Option<u32>,
    /// Whether they've marked themselves ready.
    pub ready: bool,
    /// Whether it's whoever runs the host.
    pub host: bool,
    /// Whether their machine has the map chosen, which they need to be
    /// ready.
    pub holds: bool,
    /// The share of the map they've been sent, as a whole percentage,
    /// while it's being sent them.
    pub receiving: Option<u8>,
    /// How long, in whole milliseconds, a message takes the host to get
    /// to them and back, where it measures that.
    pub ping: Option<u32>,
}

impl Guest {
    /// Whether they count as ready, as launching takes: whoever runs the
    /// host always does, and anyone else once they have the map and, on a
    /// side, have said so ([multiplayer#ready-for-launch]).
    ///
    /// [multiplayer#ready-for-launch]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
    fn counts_ready(&self) -> bool {
        self.host || (self.holds && (self.side.is_none() || self.ready))
    }
}

impl Staging {
    pub fn guest(&self, client: u32) -> Option<&Guest> {
        self.guests.iter().find(|g| g.client == client)
    }

    fn guest_mut(&mut self, client: u32) -> Option<&mut Guest> {
        self.guests.iter_mut().find(|g| g.client == client)
    }

    /// Whether someone takes side `player`.
    pub fn taken(&self, player: u32) -> bool {
        self.guests.iter().any(|g| g.side == Some(player))
    }

    /// What the machine side `player`'s computer player would belong to is
    /// known as.
    pub fn owner(&self, player: u32) -> Option<u32> {
        let host = || self.guests.iter().find(|g| g.host).map(|g| g.client);
        self.slots.owners.get(&player).copied().or_else(host)
    }

    /// Whether a computer player belonging to `client`'s machine plays side
    /// `player`.
    pub fn owns(&self, client: u32, player: u32) -> bool {
        let computer = !self.taken(player) && !self.slots.is_open(player);
        computer && self.owner(player) == Some(client)
    }

    /// Whether the people at `a` and `b` have an offer to trade sides
    /// between them, made by either.
    pub fn offered(&self, a: u32, b: u32) -> bool {
        self.offers.contains(&(a, b)) || self.offers.contains(&(b, a))
    }

    /// Whether the person at `client` is on a side.
    fn seated(&self, client: u32) -> bool {
        self.guest(client).is_some_and(|g| g.side.is_some())
    }

    /// Whether side `player` is free for someone to take: open, and nobody
    /// takes it.
    fn free(&self, player: u32) -> bool {
        self.slots.is_open(player) && !self.taken(player)
    }

    /// Whether everyone counts as ready.
    pub fn ready(&self) -> bool {
        self.guests.iter().all(Guest::counts_ready)
    }

    /// Whether it has room for someone else to come in: fewer people than
    /// its most, and a side free for them unless they may watch.
    pub fn room(&self) -> bool {
        let free = self.sides.iter().any(|&p| self.free(p));
        self.guests.len() < self.most && (self.observers || free)
    }

    /// Whether the person at `client` may have `choice` made, as things
    /// stand: whoever runs the host makes the game's choices, and each
    /// person those for their own side and their machine's computer
    /// players. While the launch counts down, only being ready or not is
    /// chosen, and stopping it.
    pub fn allows(&self, client: u32, choice: &Choice) -> bool {
        let Some(guest) = self.guest(client) else {
            return false;
        };
        if self.countdown.is_some() {
            return match choice {
                Choice::Ready(_) => guest.side.is_some(),
                Choice::Holds(_, _) => true,
                Choice::Launch(_) => guest.host,
                _ => false,
            };
        }
        let mine = |&player: &u32| self.owns(client, player);
        match choice {
            Choice::Map { .. } | Choice::Rules(_) | Choice::Preset { .. } | Choice::Launch(_) => {
                guest.host
            }
            Choice::Random(random, _) => {
                let setup = |r: &Option<tgmap::RandomMap>| r.as_ref().map(|r| r.setup.clone());
                guest.host && random.is_some() && setup(random) == setup(&self.random)
            }
            Choice::GameName(typed) | Choice::Password(typed) => {
                guest.host && typeable(typed, SETTING_LONGEST)
            }
            Choice::Most(most) => guest.host && *most > 0,
            Choice::Observers(_) => guest.host,
            Choice::Kick(client) => guest.host && self.guest(*client).is_some_and(|g| !g.host),
            Choice::Nation(player, _) | Choice::Faction(player, _) => {
                guest.side == Some(*player) || mine(player)
            }
            // People have no handicap or profile.
            Choice::Handicap(player, _) => mine(player),
            Choice::Computer(player, _) => self.free(*player) || mine(player),
            // Whoever runs the host puts out anyone's.
            Choice::Open(player) => {
                let computer = !self.taken(*player) && !self.slots.is_open(*player);
                mine(player) || (guest.host && computer)
            }
            Choice::Side(None) => guest.side.is_some() && self.observers,
            // Trading places only with their own machine's computer player.
            Choice::Side(Some(player)) => {
                self.sides.contains(player) && (self.free(*player) || mine(player))
            }
            // Whoever runs the host moves its own computer players among the
            // sides a person may take.
            Choice::Shift(from, to) => {
                let taken = |p| self.sides.contains(p);
                let to_ok = self.free(*to) || mine(to);
                guest.host && from != to && taken(from) && taken(to) && mine(from) && to_ok
            }
            // Nobody is ready without the map.
            Choice::Ready(ready) => guest.side.is_some() && (!ready || guest.holds || guest.host),
            Choice::Holds(_, _) => true,
            Choice::Name(typed) => crate::name(typed).is_some(),
            // Only between two people on sides.
            Choice::Offer(to, true) => *to != client && guest.side.is_some() && self.seated(*to),
            Choice::Offer(to, false) => self.offers.contains(&(client, *to)),
            Choice::Answer(from, accept) => {
                let both = guest.side.is_some() && self.seated(*from);
                self.offers.contains(&(*from, client)) && (both || !accept)
            }
        }
    }

    /// Clears every offer to and from the person at `client`.
    fn withdraw(&mut self, client: u32) {
        self.offers
            .retain(|&(from, to)| from != client && to != client);
    }

    /// Puts the sides in teams as `preset` has it, `sides` being those a
    /// person may then take: anyone on another goes to watch.
    fn arrange(&mut self, preset: Preset, sides: Vec<u32>) {
        self.preset = preset;
        // A side left out stands as a new map leaves one: nothing chosen
        // for it, nobody's computer player but the host's, and not open.
        for &side in self.sides.iter().filter(|s| !sides.contains(s)) {
            self.slots.empty(side);
            self.slots.open.remove(&side);
        }
        self.sides = sides;
        for guest in &mut self.guests {
            guest.side = guest.side.filter(|s| self.sides.contains(s));
        }
    }

    /// Makes `choice`, which it allows, for the person at `client`.
    fn make(&mut self, client: u32, choice: Choice) {
        let slots = &mut self.slots;
        match choice {
            Choice::Map {
                map,
                random,
                saved,
                preset,
                sides,
                rules,
                seats,
                slots: chosen,
            } => {
                self.map = map;
                self.random = random;
                self.saved = saved;
                self.rules = rules;
                self.preset = preset;
                self.sides = sides;
                *slots = *chosen;
                // Each machine has yet to say whether it has the new one.
                for guest in &mut self.guests {
                    guest.holds = guest.host;
                    guest.receiving = None;
                    guest.side = seats.get(&guest.client).copied();
                }
                // Where anyone lands, the side's theirs.
                for guest in &self.guests {
                    if let Some(side) = guest.side {
                        self.slots.open.remove(&side);
                    }
                }
            }
            Choice::Rules(rules) => self.rules = rules,
            Choice::Random(random, rules) => {
                self.random = random;
                self.rules = rules;
            }
            Choice::GameName(name) => self.name = name,
            // What it is stays with whoever runs the host.
            Choice::Password(password) => self.locked = !password.is_empty(),
            Choice::Most(most) => self.most = most,
            Choice::Observers(observers) => self.observers = observers,
            Choice::Preset { preset, sides } => self.arrange(preset, sides),
            Choice::Holds(map, holding) => {
                if map == self.map
                    && let Some(guest) = self.guest_mut(client)
                {
                    guest.holds = holding == Holding::Same;
                    if guest.holds {
                        guest.receiving = None;
                    }
                }
            }
            Choice::Nation(player, id) => {
                chosen(&mut slots.nations, player, id);
                // A faction is one of its nation's.
                slots.factions.remove(&player);
            }
            Choice::Faction(player, id) => chosen(&mut slots.factions, player, id),
            Choice::Handicap(player, id) => chosen(&mut slots.handicaps, player, id),
            Choice::Computer(player, id) => {
                slots.computer(player, id);
                slots.owners.insert(player, client);
            }
            Choice::Open(player) => slots.empty(player),
            Choice::Shift(from, to) => slots.exchange(from, to),
            Choice::Side(side) => {
                if let Some(guest) = self.guest_mut(client) {
                    let left = std::mem::replace(&mut guest.side, side);
                    self.slots.seat(left, side);
                }
            }
            Choice::Ready(ready) => {
                if let Some(guest) = self.guest_mut(client) {
                    guest.ready = ready;
                }
            }
            Choice::Offer(to, true) => _ = self.offers.insert((client, to)),
            Choice::Offer(to, false) => _ = self.offers.remove(&(client, to)),
            Choice::Answer(from, false) => _ = self.offers.remove(&(from, client)),
            Choice::Answer(from, true) => {
                let side = |s: &Staging, c| s.guest(c).and_then(|g| g.side);
                if let (Some(theirs), Some(mine)) = (side(self, from), side(self, client)) {
                    self.slots.trade(theirs, mine);
                    for (c, s) in [(from, mine), (client, theirs)] {
                        if let Some(guest) = self.guest_mut(c) {
                            guest.side = Some(s);
                        }
                    }
                    self.withdraw(from);
                    self.withdraw(client);
                }
            }
            // Whoever runs the host launches and puts people out.
            Choice::Launch(_) | Choice::Kick(_) | Choice::Name(_) => {}
        }
        // An offer is for the places the two hold, so it goes once either
        // holds none.
        let seated: Vec<u32> = (self.guests.iter())
            .filter(|g| g.side.is_some())
            .map(|g| g.client)
            .collect();
        (self.offers).retain(|&(a, b)| seated.contains(&a) && seated.contains(&b));
    }
}

/// A change to what a game being set up has chosen, asked of its host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Choice {
    /// Play `map`, or a random map, its sides in teams as `preset` has them, `sides` being
    /// those a person may take, under the world `rules` changed from
    /// their defaults.
    Map {
        map: String,
        /// The random map played in place of `map`.
        random: Option<tgmap::RandomMap>,
        /// Whether `map` is a saved game, as [`Staging::saved`] has it.
        saved: bool,
        preset: Preset,
        sides: Vec<u32>,
        rules: RuleValues,
        /// Where those in the game land: the side each takes, by what the
        /// host knows them as, those not listed watching, and what's
        /// chosen for the sides, computer players among it.
        seats: BTreeMap<u32, u32>,
        slots: Box<Slots>,
    },
    /// Play the map under these world rules changed from their defaults,
    /// keeping all else that's chosen.
    Rules(RuleValues),
    /// Play this random map, of the same type as the one chosen, under
    /// these world rules, keeping what's chosen for its sides, which are
    /// the same.
    Random(Option<tgmap::RandomMap>, RuleValues),
    /// Put the sides in teams as `preset` has them, `sides` being those a
    /// person may then take.
    Preset {
        preset: Preset,
        sides: Vec<u32>,
    },
    /// What the person's machine has of the map, by its name: one
    /// [missing](Holding::Missing) is sent the host's.
    Holds(String, Holding),
    /// The nation, faction or handicap of a side, by player id; none to
    /// leave it to chance or the map.
    Nation(u32, Option<Id>),
    Faction(u32, Option<Id>),
    Handicap(u32, Option<Id>),
    /// Put a computer player on a side nobody takes, by player id, playing
    /// by a profile, or with none, one at random.
    Computer(u32, Option<Id>),
    /// Leave a side nobody takes for nobody, by player id.
    Open(u32),
    /// Move the computer player on the first side, by player id, to the
    /// second, trading places with any computer player there.
    Shift(u32, u32),
    /// Take a side, by player id, or none to watch.
    Side(Option<u32>),
    Ready(bool),
    /// Offer the person at this client to trade sides with them, or
    /// withdraw the offer.
    Offer(u32, bool),
    /// Answer the offer of the person at this client: trade sides with
    /// them, or turn it down.
    Answer(u32, bool),
    /// Launch, counting down if everyone is ready and else asking them to
    /// become so; or stop the countdown.
    Launch(bool),
    /// Put the person at this client out of the game.
    Kick(u32),
    /// Go by the name this makes, numbered if another goes by it.
    Name(String),
    /// Call the game this, as typed.
    GameName(String),
    /// Ask this of those who come in after; none if it's empty.
    Password(String),
    /// Let in no more people than this, those already in staying.
    Most(usize),
    /// Whether people may come in or switch to watch, those watching
    /// staying.
    Observers(bool),
}

/// The most characters a game's name or password takes.
const SETTING_LONGEST: usize = 512;

/// Something everyone in a game being set up is told, or the one it's
/// about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Told {
    /// Someone has come in, going by this name.
    Joined(String),
    /// Whoever runs the host asked everyone to become ready.
    AskedReady,
    /// The launch has begun counting down.
    Counting,
    /// The seconds left before the launch.
    Count(u32),
    /// The launch has stopped counting down.
    Aborted,
    /// Someone who went by the first name goes by the second.
    Renamed(String, String),
    /// What this person asked for was refused, while the launch counts
    /// down if `counting`.
    Refused { choice: Choice, counting: bool },
    /// The host that made the game has gone, and nobody new can come in.
    NotPublic,
}

/// What reads a file of the game's data by name.
type Files = dyn Fn(&str, bool) -> Option<Vec<u8>> + Send + Sync;

/// A game held for a host that was lost.
struct Held {
    /// When it was taken charge of, from when everyone's allowance runs.
    since: Instant,
    /// Those for dropping everyone holding it, by what it knows them as.
    votes: BTreeSet<u32>,
    /// What's been asked for on the lobby screen meanwhile, and by whom.
    waiting: Vec<(u32, Waiting)>,
}

impl Held {
    fn new(since: Instant) -> Held {
        Held {
            since,
            votes: BTreeSet::new(),
            waiting: Vec::new(),
        }
    }
}

/// Something asked for during a hold, made once it ends.
enum Waiting {
    Choose(Choice),
    Tell(Hearers, String),
}

/// The host of a game being set up.
pub struct Lobby<L> {
    staging: Staging,
    /// The link to each guest, by what it knows them as.
    links: BTreeMap<u32, L>,
    /// Links to those that have yet to ask to come in.
    door: Door<L>,
    next: u32,
    password: String,
    /// What a joiner's install must match.
    install: Install,
    naming: Naming,
    /// How many seconds the launch counts down from.
    countdown: u32,
    clock: Clock,
    /// When the countdown last went down, and when everyone was last told
    /// what the game has come to.
    counted: Option<Instant>,
    told: Option<Instant>,
    /// Whether everyone is to be told where everyone else is.
    machines_changed: bool,
    /// What a host that took over from the one that made the game tells
    /// each that follows it of that, which is all it tells: it neither lets
    /// anyone new in nor launches. None for the one that made the game.
    succession: Option<Vec<ToClient>>,
    /// Who runs a host that took over, as it knows them.
    me: Option<u32>,
    /// The hold on a game whose host was lost, while it lasts.
    held: Option<Held>,
    /// Reads a file of the game's data by name, for sending the map chosen.
    files: Option<Box<Files>>,
    /// The map chosen, as [`Lobby::files`] read it, if it's one to send.
    file: Option<Arc<Vec<u8>>>,
    /// Its sending to each machine it's been sent to since it was chosen,
    /// by what the host knows it as.
    outgoing: BTreeMap<u32, Outgoing>,
}

impl<L: Link> Lobby<L> {
    /// A host of a game set up as `staging` has it, which people need
    /// `password` to come in to, if it isn't empty.
    pub fn new(staging: Staging, password: String) -> Lobby<L> {
        Lobby {
            staging: Staging {
                locked: !password.is_empty(),
                guests: Vec::new(),
                countdown: None,
                ..staging
            },
            links: BTreeMap::new(),
            door: Door::default(),
            next: 1,
            password,
            install: Install::default(),
            naming: Naming::default(),
            countdown: COUNTDOWN,
            clock: Clock::default(),
            counted: None,
            told: None,
            machines_changed: false,
            succession: None,
            me: None,
            held: None,
            files: None,
            file: None,
            outgoing: BTreeMap::new(),
        }
    }

    /// A host of the game `staging` has, taking charge of it in place of
    /// one that's gone, for the person known as `me`, at the other end of
    /// `own`. The old host's computer players go with it. Everyone else
    /// stays in the game, without a link until they follow; and each that
    /// does, whoever runs this one included, is told this one has taken
    /// over as host, that the old one quit and that the game is no longer
    /// public.
    ///
    /// One taking charge of a host that was `lost` rather than leaving
    /// holds the game instead ([multiplayer#host-lost-in-lobby]): nothing
    /// changes until the person running it drops everyone holding it, or
    /// until it's let go for a host heard from again.
    ///
    /// [multiplayer#host-lost-in-lobby]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
    pub fn take_charge(
        staging: Staging,
        password: String,
        me: u32,
        own: L,
        lost: bool,
    ) -> Lobby<L> {
        let mut lobby = Lobby::new(staging.clone(), password);
        lobby.staging = staging;
        lobby.me = Some(me);
        lobby.next = (lobby.staging.guests.iter())
            .map(|g| g.client + 1)
            .max()
            .unwrap_or(1);
        // A countdown the old host was running stands where it stopped, as
        // only the host counts ([multiplayer#lobby-host-lost-counting]).
        match lost {
            true => {
                lobby.succession = Some(Vec::new());
                lobby.held = Some(Held::new(lobby.clock.now()));
            }
            false => {
                lobby.staging.countdown = None;
                lobby.hand_over();
            }
        }
        lobby.attach(me, own);
        lobby
    }

    /// Takes over as host from the old one, which goes with its computer
    /// players and everyone else not following this one yet, telling
    /// everyone and each that follows later.
    fn hand_over(&mut self) {
        let me = self.me.expect("only one that took charge hands over");
        let old = self.staging.guests.iter().find(|g| g.host).cloned();
        if let Some(old) = &old {
            let theirs: Vec<u32> = (self.staging.sides.iter().copied())
                .filter(|&p| self.staging.owns(old.client, p))
                .collect();
            for player in theirs {
                self.staging.slots.empty(player);
            }
        }
        // Everyone else has yet to follow while it's taking over as the
        // old host goes; once a hold ends, only those holding it go.
        let held = self.held.is_some();
        self.tell(&ToClient::Succeeded(me));
        let mut lines = vec![ToClient::Succeeded(me)];
        let going: Vec<Guest> = (self.staging.guests.iter())
            .filter(|g| g.client != me && (g.host || held && !self.links.contains_key(&g.client)))
            .cloned()
            .collect();
        for gone in going {
            self.part(gone.client, false);
            lines.push(ToClient::Left(Gone {
                client: gone.client,
                players: gone.side.into_iter().collect(),
                name: gone.name,
                kicked: false,
            }));
        }
        lines.push(ToClient::Told(Told::NotPublic));
        self.tell(&ToClient::Told(Told::NotPublic));
        for guest in &mut self.staging.guests {
            guest.host = guest.client == me;
            guest.holds |= guest.host;
        }
        // Those still to follow hear it all as they do.
        self.succession = Some(if held { Vec::new() } else { lines });
        self.machines_changed = true;
    }

    /// Ends the hold, dropping everyone holding it and taking over as host,
    /// then makes what was asked for meanwhile, in order.
    fn drop_holding(&mut self, gone: &mut Vec<(u32, bool)>) -> bool {
        self.hand_over();
        let Some(held) = self.held.take() else {
            return true;
        };
        for (client, asked) in held.waiting {
            match asked {
                Waiting::Choose(choice) => {
                    self.choose(client, choice, gone);
                }
                Waiting::Tell(to, words) => self.pass_on(client, to, words),
            }
        }
        true
    }

    /// Whether the game is held for a host that was lost.
    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    /// How everyone stands while the game is held: whoever runs it in
    /// charge, and everyone not following it disconnected.
    fn status(&self) -> Status {
        let me = self.me;
        let held = self.held.as_ref();
        let connected = |client: u32| self.links.contains_key(&client);
        let seats = (self.staging.guests.iter())
            .map(|g| Seated {
                client: g.client,
                players: g.side.into_iter().collect(),
                name: g.name.clone(),
                host: Some(g.client) == me,
                standing: match connected(g.client) {
                    true => Standing::Ok,
                    false => Standing::Disconnected,
                },
                vote: held.is_some_and(|h| h.votes.contains(&g.client)),
                kicking: Vec::new(),
                ping: g.ping,
            })
            .collect();
        let voters: Vec<u32> = self.links.keys().copied().collect();
        let votes = held.map_or(0, |h| voters.iter().filter(|c| h.votes.contains(c)).count());
        let left = held.map(|h| {
            let passed = self.clock.now().saturating_duration_since(h.since);
            crate::host::ALLOWANCE.saturating_sub(passed)
        });
        Status {
            seats,
            held: held.is_some(),
            votes: votes as u32,
            needed: crate::majority(voters.len()),
            countdown: left.map(|left| left.as_secs_f32().ceil() as u32),
            kicks_needed: 0,
        }
    }

    /// Whether it took over from the host that made the game.
    pub fn successor(&self) -> bool {
        self.succession.is_some()
    }

    /// Has the person at `client` reached over `link`, telling them of
    /// the host taking over.
    fn attach(&mut self, client: u32, mut link: L) {
        for line in self.succession.iter().flatten() {
            let _ = link.send(encode(line));
        }
        self.links.insert(client, link);
        self.machines_changed = true;
        self.tell_staging();
    }

    /// Takes on someone the old host left behind, at the other end of
    /// `link`, that offers to `follow` this one: one it knows of, ranked
    /// below whoever runs it.
    fn follow(&mut self, mut link: L, follow: Follow) -> Result<u32, Refusal> {
        let own = self.me;
        let known = self.staging.guest(follow.client).is_some();
        let below = own.is_some_and(|own| follow.client > own);
        let leading = encode(&ToClient::Leading { received: 0 });
        if self.succession.is_none() || !known || !below || link.send(leading).is_err() {
            refuse(&mut link, Refusal::Lost);
            return Err(Refusal::Lost);
        }
        self.attach(follow.client, link);
        Ok(follow.client)
    }

    /// Where each person is that can be reached, but whoever runs it.
    fn machines(&self) -> Vec<Machine> {
        (self.links.iter())
            .filter_map(|(&client, link)| {
                Some(Machine {
                    client,
                    at: link.address()?,
                    computers: Vec::new(),
                })
            })
            .collect()
    }

    pub fn staging(&self) -> &Staging {
        &self.staging
    }

    /// What those coming in are asked for; empty for nothing.
    pub fn password(&self) -> &str {
        &self.password
    }

    /// Has it tell the time by `clock`.
    pub fn clock(&mut self, clock: Clock) {
        self.clock = clock;
        if let Some(held) = &mut self.held {
            held.since = self.clock.now();
        }
    }

    /// Has it name those in the game by `naming`.
    pub fn name_by(&mut self, naming: Naming) {
        self.naming = naming;
    }

    /// Lets in only those whose install matches `install`, this machine's.
    pub fn installed(&mut self, install: Install) {
        self.install = install;
    }

    /// Has it send the map or saved game chosen to machines without it,
    /// reading it with `read`, by its name as [`Staging`] has it and
    /// whether it's a saved game.
    pub fn files_from(
        &mut self,
        read: impl Fn(&str, bool) -> Option<Vec<u8>> + Send + Sync + 'static,
    ) {
        self.files = Some(Box::new(read));
        self.read_map();
    }

    /// Reads the map chosen afresh, to send to those without it: not a
    /// random map, whose data isn't sent.
    fn read_map(&mut self) {
        let staging = &self.staging;
        let read =
            (self.files.as_ref()).filter(|_| staging.random.is_none() && sendable(&staging.map));
        self.file = (read.and_then(|read| read(&staging.map, staging.saved))).map(Arc::new);
        self.staging.sum = self.file.as_deref().map(|f| crate::sum(f));
        self.outgoing.clear();
    }

    /// Has the launch count down from `seconds` rather than
    /// [`COUNTDOWN`].
    pub fn count_down_from(&mut self, seconds: u32) {
        self.countdown = seconds.max(1);
    }

    /// Lets in a person at the other end of `link` going by `name`,
    /// numbered if anyone in the game does already, who asked with
    /// `password`; one that isn't let in is told why. The first let in is
    /// whoever runs the host. Returns what it's known as.
    pub fn admit(&mut self, link: L, name: &str, password: &str) -> Result<u32, Refusal> {
        let install = self.install.clone();
        self.take_in(link, name, password, &install)
    }

    /// As [`Lobby::admit`], for one on a machine with `install`.
    fn take_in(
        &mut self,
        mut link: L,
        name: &str,
        password: &str,
        install: &Install,
    ) -> Result<u32, Refusal> {
        let own = &self.install;
        let taken = |name: &str| self.staging.guests.iter().any(|g| g.name == name);
        let name = crate::name(name).map(|n| crate::unique(&n, &self.naming.numbered, taken));
        let host = self.links.is_empty();
        // One with no name a person can go by is taken as lost.
        let refused = (self.succession.as_ref().map(|_| Refusal::NotOriginal))
            .or_else(|| name.is_none().then_some(Refusal::Lost))
            .or_else(|| self.staging.countdown.map(|_| Refusal::Begun))
            .or_else(|| other_version(own, install))
            .or_else(|| (!host && password != self.password).then_some(Refusal::Password))
            .or_else(|| other_data(own, install))
            .or_else(|| (!host && !self.staging.room()).then_some(Refusal::Full))
            .or_else(|| {
                let entered = link.send(encode(&ToClient::Entered {
                    client: self.next,
                    name: name.clone().unwrap_or_default(),
                }));
                entered.err().map(|_| Refusal::Lost)
            });
        if let Some(refusal) = refused {
            refuse(&mut link, refusal);
            return Err(refusal);
        }
        let client = self.next;
        self.next += 1;
        let name = name.expect("a guest is let in with a name");
        // Where nobody may watch, they take the first side free.
        let free = self.staging.sides.iter().find(|&&p| self.staging.free(p));
        let side = free.copied().filter(|_| !self.staging.observers && !host);
        if side.is_some() {
            self.staging.slots.seat(None, side);
        }
        self.staging.guests.push(Guest {
            client,
            name: name.clone(),
            side,
            ready: false,
            host,
            holds: host,
            receiving: None,
            ping: None,
        });
        self.links.insert(client, link);
        self.machines_changed = true;
        self.tell_staging();
        self.tell(&ToClient::Told(Told::Joined(name)));
        Ok(client)
    }

    /// Takes a link to someone who has yet to say what they want, which
    /// [`Lobby::seat`] lets in once they have.
    pub fn greet(&mut self, link: L) {
        self.door.greet(link, self.clock.now());
    }

    /// Lets in those greeted that have since asked to come in, each as
    /// [`Lobby::admit`] would, returning what became of each that asked.
    pub fn seat(&mut self) -> Vec<Result<u32, Refusal>> {
        let asked = self.door.asked(self.clock.now(), false);
        (asked.into_iter())
            .map(|asked| {
                let (link, join) = asked?;
                match join.follow {
                    Some(follow) => self.follow(link, follow),
                    None => self.take_in(link, &join.name, &join.password, &join.install),
                }
            })
            .collect()
    }

    /// Hears from everyone in the game, making what they choose that
    /// they may and passing on what they say, and counts the launch down.
    /// Whether the game is to launch now.
    pub fn turn(&mut self) -> bool {
        let now = self.clock.now();
        let mut changed = false;
        let mut gone = Vec::new();
        let clients: Vec<u32> = self.links.keys().copied().collect();
        for client in clients {
            while let Some(link) = self.links.get_mut(&client) {
                let heard = match link.receive() {
                    Ok(None) => break,
                    Ok(Some(m)) if m.len() <= LONGEST_CHOSEN => decode::<ToHost>(&m),
                    // One cut off during a hold holds it too, rather than
                    // leaving: it goes only when everyone holding it does.
                    Err(_) if self.held.is_some() => {
                        self.links.remove(&client);
                        changed = true;
                        break;
                    }
                    Ok(Some(_)) | Err(_) => None,
                };
                let held = self.held.as_mut();
                match heard {
                    // What's done on the lobby screen waits out a hold
                    // ([multiplayer#lobby-held]); the dialog's chat doesn't.
                    Some(ToHost::Choose(choice)) if let Some(held) = held => {
                        held.waiting.push((client, Waiting::Choose(choice)));
                    }
                    Some(ToHost::Tell { to, words }) if let Some(held) = held => {
                        held.waiting.push((client, Waiting::Tell(to, words)));
                    }
                    // Only the vote of whoever runs it drops anyone
                    // ([multiplayer#lobby-drop]); the rest are only counted.
                    Some(ToHost::Vote(true)) if held.is_some() && self.me == Some(client) => {
                        changed |= self.drop_holding(&mut gone);
                    }
                    Some(ToHost::Vote(vote)) if let Some(held) = held => {
                        match vote {
                            true => held.votes.insert(client),
                            false => held.votes.remove(&client),
                        };
                        changed = true;
                    }
                    Some(ToHost::Choose(choice)) => {
                        changed |= self.choose(client, choice, &mut gone);
                    }
                    Some(ToHost::Say(words)) if worth_saying(&words) => {
                        self.pass_on(client, Hearers::All, words);
                    }
                    Some(ToHost::Tell { to, words }) if worth_saying(&words) => {
                        self.pass_on(client, to, words);
                    }
                    Some(ToHost::Got { sum, upto }) => changed |= self.got(client, sum, upto),
                    Some(ToHost::Leave) | None => {
                        gone.push((client, false));
                        break;
                    }
                    // Nothing else means anything before launch.
                    Some(_) => {}
                }
            }
        }
        for guest in &mut self.staging.guests {
            let ping = self.links.get(&guest.client).and_then(ping);
            changed |= std::mem::replace(&mut guest.ping, ping) != ping;
        }
        let left = !gone.is_empty();
        for (client, kicked) in gone {
            changed |= self.part(client, kicked);
        }
        self.send_parts();
        // Anyone going or no longer ready stops it, even as it starts; but
        // one the old host was running stands for good.
        let frozen = self.succession.is_some();
        if self.staging.countdown.is_some() && !frozen && (left || !self.staging.ready()) {
            self.abort();
            changed = true;
        }
        changed |= self.count_down(now);
        let due = self.told.is_none_or(|t| now >= t + TOLD);
        if changed || due {
            self.told = Some(now);
            self.tell_staging();
            if self.held.is_some() {
                let status = ToClient::Status(self.status());
                self.tell(&status);
            }
        }
        if std::mem::take(&mut self.machines_changed) {
            let machines = self.machines();
            self.tell(&ToClient::Machines(machines));
        }
        self.staging.countdown == Some(0)
    }

    /// Has the person at `client` have `choice` made, if they may, or
    /// tells them it's refused, adding anyone put out to `gone`. Whether
    /// anything changed.
    fn choose(&mut self, client: u32, choice: Choice, gone: &mut Vec<(u32, bool)>) -> bool {
        let counting = self.staging.countdown.is_some();
        if !self.staging.allows(client, &choice) {
            let refused = Told::Refused { choice, counting };
            self.tell_one(client, &ToClient::Told(refused));
            return false;
        }
        match choice {
            // Pressed again while it counts down, nothing.
            Choice::Launch(true) if counting => false,
            Choice::Launch(true) if self.succession.is_some() => {
                self.tell_one(client, &ToClient::Told(Told::NotPublic));
                false
            }
            Choice::Launch(true) if !self.staging.ready() => {
                self.tell(&ToClient::Told(Told::AskedReady));
                false
            }
            Choice::Launch(true) => {
                self.staging.countdown = Some(self.countdown);
                self.counted = Some(self.clock.now());
                self.tell(&ToClient::Told(Told::Counting));
                self.tell(&ToClient::Told(Told::Count(self.countdown)));
                true
            }
            // A countdown the old host was running isn't this one's to stop.
            Choice::Launch(false) if self.succession.is_some() => false,
            Choice::Launch(false) => {
                let stopped = counting;
                if stopped {
                    self.abort();
                }
                stopped
            }
            Choice::Kick(target) => {
                gone.push((target, true));
                false
            }
            Choice::Name(typed) => self.rename(client, &typed),
            Choice::Password(password) => {
                self.staging
                    .make(client, Choice::Password(password.clone()));
                self.password = password;
                true
            }
            Choice::Holds(map, holding) => {
                let now = map == self.staging.map;
                self.staging.make(client, Choice::Holds(map, holding));
                if now && holding == Holding::Missing {
                    self.send_map(client);
                }
                true
            }
            choice => {
                let map = matches!(choice, Choice::Map { .. });
                self.staging.make(client, choice);
                if map {
                    self.read_map();
                }
                true
            }
        }
    }

    /// Starts sending the map chosen to the person at `client`, whose
    /// machine is without it, unless it has been sent it already since it
    /// was chosen: it's sent once.
    fn send_map(&mut self, client: u32) {
        let map = self.staging.map.clone();
        let Some(guest) = self.staging.guest_mut(client) else {
            return;
        };
        match (&self.file, self.outgoing.get(&client)) {
            (Some(file), None) if !guest.host => {
                let outgoing = Outgoing::new(map, file.clone());
                guest.receiving = Some(outgoing.percent());
                self.outgoing.insert(client, outgoing);
            }
            (_, Some(outgoing)) if !outgoing.done() => {}
            // Sent, but it still hasn't the map.
            _ => guest.receiving = None,
        }
    }

    /// Takes the word of the person at `client` that their machine has
    /// the first `upto` bytes of the file being sent whose sum is `sum`.
    /// Whether the share it has to show changed.
    fn got(&mut self, client: u32, sum: u64, upto: u64) -> bool {
        let (Some(outgoing), Some(guest)) = (
            self.outgoing.get_mut(&client),
            self.staging.guests.iter_mut().find(|g| g.client == client),
        ) else {
            return false;
        };
        outgoing.had(sum, upto);
        let receiving = (!guest.holds).then(|| outgoing.percent());
        std::mem::replace(&mut guest.receiving, receiving) != receiving
    }

    /// Sends each machine being sent the map what's next of it.
    fn send_parts(&mut self) {
        for (client, outgoing) in &mut self.outgoing {
            let Some(link) = self.links.get_mut(client) else {
                continue;
            };
            for part in outgoing.parts() {
                let _ = link.send(encode(&ToClient::Part(part)));
            }
        }
    }

    /// Has the person at `client` go by the name `typed` makes, numbered
    /// if anyone else goes by it, telling everyone. Whether it changed.
    fn rename(&mut self, client: u32, typed: &str) -> bool {
        let guests = &self.staging.guests;
        let taken = |name: &str| guests.iter().any(|g| g.client != client && g.name == name);
        let name = crate::name(typed).map(|n| crate::unique(&n, &self.naming.numbered, taken));
        let guest = self.staging.guests.iter_mut().find(|g| g.client == client);
        let (Some(name), Some(guest)) = (name, guest) else {
            return false;
        };
        if guest.name == name {
            return false;
        }
        let was = std::mem::replace(&mut guest.name, name.clone());
        self.tell(&ToClient::Told(Told::Renamed(was, name)));
        true
    }

    /// Tells everyone what the person at `client` said for those `to`
    /// names.
    fn pass_on(&mut self, client: u32, to: Hearers, words: String) {
        let guest = self.staging.guest(client);
        let name = guest.map(|g| g.name.clone()).unwrap_or_default();
        let from = guest.and_then(|g| g.side);
        self.tell(&ToClient::Said(Said {
            from,
            name,
            words,
            to,
        }));
    }

    /// Stops the launch counting down, or launching once it has, telling
    /// everyone.
    pub fn stop(&mut self) {
        if self.staging.countdown.is_some() {
            self.abort();
            self.tell_staging();
        }
    }

    fn abort(&mut self) {
        self.staging.countdown = None;
        self.counted = None;
        self.tell(&ToClient::Told(Told::Aborted));
    }

    /// Counts the launch down a second at a time by the host's clock,
    /// telling everyone each second left. Whether it went down.
    fn count_down(&mut self, now: Instant) -> bool {
        let (Some(left), Some(counted)) = (self.staging.countdown, self.counted) else {
            return false;
        };
        if now < counted + Duration::from_secs(1) {
            return false;
        }
        self.counted = Some(counted + Duration::from_secs(1));
        let left = left.saturating_sub(1);
        self.staging.countdown = Some(left);
        // It launches at nought, which isn't told.
        if left > 0 {
            self.tell(&ToClient::Told(Told::Count(left)));
        }
        true
    }

    /// Lets go of the guest at `client`, telling everyone, the one put out
    /// too if it was. Whether there was one.
    fn part(&mut self, client: u32, kicked: bool) -> bool {
        let guests = &mut self.staging.guests;
        // One the old host left behind may have yet to follow.
        let link = self.links.remove(&client);
        let Some(at) = guests.iter().position(|g| g.client == client) else {
            return false;
        };
        let guest = guests.remove(at);
        self.outgoing.remove(&client);
        self.staging.withdraw(client);
        if let Some(side) = guest.side {
            self.staging.slots.empty(side);
        }
        // Their machine's computer players go with them.
        let slots = &mut self.staging.slots;
        let theirs: Vec<u32> = (slots.owners.iter())
            .filter(|&(_, &c)| c == client)
            .map(|(&p, _)| p)
            .collect();
        for player in theirs {
            slots.empty(player);
        }
        let left = ToClient::Left(Gone {
            client,
            players: guest.side.into_iter().collect(),
            name: guest.name,
            kicked,
        });
        if kicked && let Some(mut link) = link {
            let _ = link.send(encode(&left));
        }
        self.machines_changed = true;
        self.tell(&left);
        true
    }

    fn tell_staging(&mut self) {
        let staging = ToClient::Staging(self.staging.clone());
        self.tell(&staging);
    }

    /// Tells everyone in the game `message`, letting go of any whose link
    /// is lost on the next turn.
    fn tell(&mut self, message: &ToClient) {
        let message = encode(message);
        for link in self.links.values_mut() {
            let _ = link.send(message.clone());
        }
    }

    fn tell_one(&mut self, client: u32, message: &ToClient) {
        if let Some(link) = self.links.get_mut(&client) {
            let _ = link.send(encode(message));
        }
    }

    /// Launches the game as `setup`, between the sides `sides`: hands
    /// everyone on to the match's host, each to play the side they took or
    /// watch and to run the computer players their machine added, whoever
    /// ran this one trusted to run that one too. Everyone,
    /// whoever runs it included, sets up their copy of the match from
    /// here, and the host is given its own with [`Host::build`]. The lobby
    /// is kept, with nobody in it, for the match to [go back
    /// to](Lobby::reopen).
    pub fn launch(&mut self, setup: Setup, sides: tgsim::Sides) -> Host<L> {
        let mut host = Host::awaiting(setup, sides);
        host.name_by(self.naming.clone());
        host.installed(self.install.clone());
        host.multiplayer();
        let (staging, mut links) = (&self.staging, std::mem::take(&mut self.links));
        for guest in &staging.guests {
            let Some(link) = links.remove(&guest.client) else {
                continue;
            };
            let players = guest.side.into_iter().collect();
            // The host's own run with the host, as do those of no machine.
            let theirs = |&(&p, &c): &(&u32, &u32)| c == guest.client && staging.owns(c, p);
            let computers = match guest.host {
                true => Vec::new(),
                false => staging
                    .slots
                    .owners
                    .iter()
                    .filter(theirs)
                    .map(|(&p, _)| p)
                    .collect(),
            };
            // Known in the match as in the game, so whoever ends up
            // hosting the match knows each by what the game does.
            let name = Some(guest.name.clone());
            let Ok(id) = host.admit_as(guest.client, link, players, computers, name) else {
                continue;
            };
            if guest.host {
                host.trust(id);
            }
        }
        host.want(host.clients());
        host
    }

    /// Takes the game back to its lobby once the match it [launched](Lobby::launch)
    /// has ended ([multiplayer#back-to-lobby]), with those still in it at
    /// the other end of `back`, by what the match's host knew them as
    /// ([`Host::close`]). Each is let in again as they were, on the side
    /// they launched with, nobody ready; anyone not back is gone from it,
    /// with the computer players their machine added, and nothing is said
    /// of it.
    ///
    /// [multiplayer#back-to-lobby]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
    pub fn reopen(&mut self, back: Vec<(u32, L)>) {
        let mut back: BTreeMap<u32, L> = back.into_iter().collect();
        let gone = |back: &BTreeMap<u32, L>, guests: &[Guest]| -> Vec<u32> {
            (guests.iter().map(|g| g.client))
                .filter(|c| !back.contains_key(c))
                .collect()
        };
        // Those that left the match, before anyone's back to be told.
        for client in gone(&back, &self.staging.guests) {
            self.part(client, false);
        }
        self.staging.countdown = None;
        (self.counted, self.told, self.held) = (None, None, None);
        for guest in &mut self.staging.guests {
            (guest.ready, guest.receiving, guest.ping) = (false, None, None);
            let Some(mut link) = back.remove(&guest.client) else {
                continue;
            };
            let entered = ToClient::Entered {
                client: guest.client,
                name: guest.name.clone(),
            };
            if link.send(encode(&entered)).is_ok() {
                self.links.insert(guest.client, link);
            }
        }
        for client in gone(&self.links, &self.staging.guests) {
            self.part(client, false);
        }
        self.machines_changed = true;
        self.tell_staging();
    }

    /// The game launched as `staging` had it, taken back to by `me`, who
    /// took over hosting its match from the host that launched it, with
    /// those still in the match at the other end of `back`
    /// ([multiplayer#lobby-return-after-handover]). As [`Lobby::reopen`],
    /// but the game is no longer public, as everyone is told again.
    ///
    /// [multiplayer#lobby-return-after-handover]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
    pub fn reopen_after_handover(staging: Staging, me: u32, back: Vec<(u32, L)>) -> Lobby<L> {
        let mut lobby = Lobby::new(staging.clone(), String::new());
        lobby.staging = staging;
        lobby.me = Some(me);
        lobby.next = (lobby.staging.guests.iter())
            .map(|g| g.client + 1)
            .max()
            .unwrap_or(1);
        lobby.hand_over();
        // Everyone's back already, so nobody's to follow it.
        lobby.succession = Some(Vec::new());
        lobby.reopen(back);
        lobby.tell(&ToClient::Told(Told::NotPublic));
        lobby
    }
}

/// Asks the host of a game being set up, at the other end of `link`, to
/// let in a person going by `name` with the game's `password`, from a
/// machine with `install`.
pub fn enter_lobby(
    link: &mut impl Link,
    name: String,
    password: String,
    install: Install,
) -> Result<(), Lost> {
    ask_in(link, Vec::new(), name, password, install)
}

/// A person's end of a game being set up.
pub struct Entry<L> {
    link: L,
    /// What the host knows them as, and what they go by.
    me: u32,
    name: String,
    staging: Staging,
    /// How many times the host has said what the game has come to.
    staged: u64,
    said: Vec<Said>,
    left: Vec<Gone>,
    told: Vec<Told>,
    /// Where every other machine is, as the host last said.
    machines: Vec<Machine>,
    /// Those heard to take over as host since this was last asked.
    succeeded: Vec<u32>,
    /// The file being sent this machine, as much as has come, and the
    /// last that came whole, by name.
    incoming: Incoming,
    received: Option<(String, Vec<u8>)>,
    /// How everyone stands while the game is held for a lost host, as the
    /// one in charge last said.
    status: Option<Status>,
    clock: Clock,
    /// When the host was last heard from, and when it was last listened
    /// for.
    heard_at: Instant,
    listened: Instant,
    /// Whether the host has gone unheard for long enough to be lost.
    lost: bool,
    /// The link to a host that was lost, kept while the game is held for
    /// it in case it's heard from again.
    old: Option<L>,
    /// Whether it went back to that host, since this was last asked.
    back: bool,
}

impl<L: Link> Entry<L> {
    /// What the host of a game at the other end of `link` first says to
    /// one who asked to come in: the person's end of the game, once it's
    /// let them in, or else the link back while it has yet to say.
    pub fn entered(mut link: L) -> Result<Result<Entry<L>, L>, NotJoined> {
        match first_answer(&mut link)? {
            None => Ok(Err(link)),
            Some(ToClient::Entered { client, name }) => Ok(Ok(Entry {
                link,
                me: client,
                name,
                staging: Staging::default(),
                staged: 0,
                said: Vec::new(),
                left: Vec::new(),
                told: Vec::new(),
                machines: Vec::new(),
                succeeded: Vec::new(),
                incoming: Incoming::default(),
                received: None,
                status: None,
                clock: Clock::default(),
                heard_at: Instant::now(),
                listened: Instant::now(),
                lost: false,
                old: None,
                back: false,
            })),
            Some(_) => Err(NotJoined::Lost),
        }
    }

    pub fn me(&self) -> u32 {
        self.me
    }

    /// What the person goes by in the game.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn staging(&self) -> &Staging {
        &self.staging
    }

    /// How many times the host has said what the game has come to, which
    /// goes up each time it says.
    pub fn staged(&self) -> u64 {
        self.staged
    }

    /// Asks the host for `choice`, which it makes if the person may.
    pub fn choose(&mut self, choice: Choice) -> Result<(), Lost> {
        self.send(ToHost::Choose(choice))
    }

    /// Says `words` to everyone in the game.
    pub fn say(&mut self, words: String) -> Result<(), Lost> {
        self.send(ToHost::Say(words))
    }

    /// Says `words` for those `to` names.
    pub fn say_to(&mut self, to: Hearers, words: String) -> Result<(), Lost> {
        self.send(ToHost::Tell { to, words })
    }

    /// Leaves the game.
    pub fn leave(mut self) {
        let _ = self.send(ToHost::Leave);
    }

    fn send(&mut self, message: ToHost) -> Result<(), Lost> {
        self.link.send(encode(&message))
    }

    /// What's been said since it was last asked.
    pub fn take_said(&mut self) -> Vec<Said> {
        std::mem::take(&mut self.said)
    }

    /// Who has gone since it was last asked.
    pub fn take_left(&mut self) -> Vec<Gone> {
        std::mem::take(&mut self.left)
    }

    /// What the host has told since it was last asked.
    pub fn take_told(&mut self) -> Vec<Told> {
        std::mem::take(&mut self.told)
    }

    /// The map the host has sent this machine, by its name in the game's
    /// data, once all of it has come, if it's still the map chosen.
    pub fn take_received(&mut self) -> Option<(String, Vec<u8>)> {
        let received = self.received.take();
        received.filter(|(name, _)| *name == self.staging.map)
    }

    /// Those heard to take over as host since this was last asked.
    pub fn take_succeeded(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.succeeded)
    }

    /// Where every other machine is, as the host last said.
    pub fn machines(&self) -> &[Machine] {
        &self.machines
    }

    /// Has it follow the one at the other end of `link` in place of a host
    /// that's gone. One that was lost is kept to, should it be heard from
    /// again before the one followed takes over from it.
    pub fn follow(&mut self, link: L) {
        let was = std::mem::replace(&mut self.link, link);
        if self.lost && self.old.is_none() {
            self.old = Some(was);
        }
        self.lost = false;
        self.heard_at = self.clock.now();
    }

    /// Has it tell the time by `clock`.
    pub fn clock(&mut self, clock: Clock) {
        self.clock = clock;
        (self.heard_at, self.listened) = (self.clock.now(), self.clock.now());
    }

    /// Whether the host has gone unheard from for long enough to be taken
    /// as lost ([multiplayer#host-lost-in-lobby]), rather than leaving,
    /// which [`Entry::listen`] finds.
    ///
    /// [multiplayer#host-lost-in-lobby]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
    pub fn host_lost(&self) -> bool {
        self.lost
    }

    /// How everyone stands while the game is held for a host that was
    /// lost, as the one in charge says; none once it's let go.
    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// Whether it still keeps to a host that was lost, the game being held
    /// for it.
    pub fn holding(&self) -> bool {
        self.old.is_some()
    }

    /// Whether, since this was last asked, a host that was lost was heard
    /// from again, and the game went back to it as it stood.
    pub fn take_back(&mut self) -> bool {
        std::mem::take(&mut self.back)
    }

    /// Says whether the person is for dropping those holding the game.
    pub fn vote(&mut self, vote: bool) -> Result<(), Lost> {
        self.send(ToHost::Vote(vote))
    }

    /// Goes back to the host that was lost, now that it's heard from again
    /// or the one followed in its place has gone.
    fn go_back(&mut self, now: Instant) {
        if let Some(old) = self.old.take() {
            self.link = old;
            (self.status, self.back, self.lost) = (None, true, false);
            self.heard_at = now;
        }
    }

    /// Hears what the host has said: the match to set up, and the link to
    /// play it over, once the game has launched; until then, `None`.
    pub fn listen(&mut self) -> Result<Option<Welcome>, NotJoined> {
        let now = self.clock.now();
        // Time this machine spent on other things doesn't count against
        // the host.
        let away = now.saturating_duration_since(self.listened);
        if away > UNHEARD / 2 {
            self.heard_at += away;
        }
        self.listened = now;
        if let Some(old) = &mut self.old {
            match old.receive() {
                Ok(None) => {}
                Ok(Some(_)) => self.go_back(now),
                Err(_) => self.old = None,
            }
        }
        loop {
            let heard = match self.link.receive() {
                Ok(heard) => heard,
                // With the one in charge gone, the hold is the old host's.
                Err(_) if self.old.is_some() => {
                    self.go_back(now);
                    continue;
                }
                Err(_) => return Err(NotJoined::Lost),
            };
            let Some(message) = heard else {
                self.lost |= unheard(&self.link, self.heard_at, now, UNHEARD);
                return Ok(None);
            };
            self.heard_at = now;
            match decode(&message) {
                Some(ToClient::Staging(staging)) => {
                    if let Some(me) = staging.guest(self.me) {
                        self.name = me.name.clone();
                    }
                    self.incoming.only(&staging.map);
                    self.staging = staging;
                    self.staged += 1;
                }
                Some(ToClient::Part(part)) => {
                    let sum = part.sum;
                    let (had, whole) = self.incoming.take(part);
                    if let Some(upto) = had {
                        self.send(ToHost::Got { sum, upto })
                            .map_err(|_| NotJoined::Lost)?;
                    }
                    self.received = whole.or(self.received.take());
                }
                Some(ToClient::Said(said)) => self.said.push(said),
                Some(ToClient::Told(told)) => self.told.push(told),
                Some(ToClient::Left(gone)) if gone.client == self.me => {
                    return Err(NotJoined::Refused(Refusal::Kicked));
                }
                Some(ToClient::Left(gone)) => self.left.push(gone),
                Some(ToClient::Machines(machines)) => self.machines = machines,
                Some(ToClient::Succeeded(client)) => {
                    // Whoever it followed in a hold has taken over for good.
                    (self.old, self.status) = (None, None);
                    self.succeeded.push(client);
                }
                Some(ToClient::Status(status)) => self.status = Some(status),
                Some(ToClient::Start(welcome)) => return Ok(Some(welcome)),
                Some(ToClient::Refused(refusal)) => return Err(NotJoined::Refused(refusal)),
                Some(_) => {}
                None => return Err(NotJoined::Lost),
            }
        }
    }

    /// The link to the host, to play the match over once it's launched.
    pub fn into_link(self) -> L {
        self.link
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Client, Local, pair};

    fn staging() -> Staging {
        Staging {
            name: "Host's Game".into(),
            most: 3,
            observers: true,
            map: "field".into(),
            sides: vec![1, 2],
            slots: Slots::left_open(&[1, 2]),
            ..Default::default()
        }
    }

    /// A lobby with whoever runs it in, and the clock it tells the time by.
    /// World rules for a game at night with no fog.
    fn night() -> RuleValues {
        [
            ("FogOfWar".into(), "NONE".into()),
            ("Sun".into(), "sun_night".into()),
        ]
        .into()
    }

    fn hosted() -> (Lobby<Local>, Entry<Local>, Clock) {
        let clock = Clock::stopped();
        let mut lobby = Lobby::new(staging(), "sesame".into());
        lobby.clock(clock.clone());
        let (ours, theirs) = pair();
        assert_eq!(lobby.admit(ours, "Host", ""), Ok(1));
        let mut entry = entered(theirs);
        lobby.turn();
        entry.listen().unwrap();
        entry.take_told();
        (lobby, entry, clock)
    }

    fn entered(link: Local) -> Entry<Local> {
        match Entry::entered(link) {
            Ok(Ok(entry)) => entry,
            _ => panic!("not let in"),
        }
    }

    /// Someone asking to come in as `name` with `password`.
    fn ask(
        lobby: &mut Lobby<Local>,
        name: &str,
        password: &str,
    ) -> Result<Entry<Local>, NotJoined> {
        ask_from(lobby, name, password, Install::default())
    }

    /// As [`ask`], from a machine with `install`.
    fn ask_from(
        lobby: &mut Lobby<Local>,
        name: &str,
        password: &str,
        install: Install,
    ) -> Result<Entry<Local>, NotJoined> {
        let (ours, mut theirs) = pair();
        lobby.greet(ours);
        enter_lobby(&mut theirs, name.into(), password.into(), install).unwrap();
        lobby.seat();
        Entry::entered(theirs).map(|e| e.unwrap_or_else(|_| panic!("unanswered")))
    }

    fn turn(lobby: &mut Lobby<Local>, entries: &mut [&mut Entry<Local>]) -> bool {
        let launch = lobby.turn();
        for entry in entries {
            assert_eq!(entry.listen(), Ok(None));
        }
        launch
    }

    /// Someone coming in at `at`, as the host hears them from there.
    fn ask_at(lobby: &mut Lobby<Local>, name: &str, at: std::net::SocketAddr) -> Entry<Local> {
        let (ours, mut theirs) = pair();
        lobby.greet(ours.at(at));
        enter_lobby(
            &mut theirs,
            name.into(),
            "sesame".into(),
            Install::default(),
        )
        .unwrap();
        lobby.seat();
        entered(theirs)
    }

    /// Dials another machine over a pair, keeping the far end.
    struct Dial(Option<Local>, Vec<(std::net::SocketAddr, Local)>);

    impl crate::succession::Reach<Local> for Dial {
        fn dial(&mut self, at: std::net::SocketAddr) {
            let (ours, theirs) = pair();
            self.0 = Some(theirs);
            self.1.push((at, ours));
        }
        fn dialled(&mut self) -> Vec<(std::net::SocketAddr, Local)> {
            std::mem::take(&mut self.1)
        }
    }

    /// A game hosted with Bob and Cy in it, a computer player on side 2,
    /// whose host has stopped: Bob, ranked first, has taken charge of a
    /// hold, and Cy follows him.
    #[allow(clippy::type_complexity)]
    fn held() -> (
        Lobby<Local>,
        Entry<Local>,
        Lobby<Local>,
        Entry<Local>,
        Entry<Local>,
    ) {
        use crate::succession::Succession;
        let (mut lobby, host, clock) = hosted();
        let (two, three) = (([10, 0, 0, 2], 1).into(), ([10, 0, 0, 3], 1).into());
        let mut bob = ask_at(&mut lobby, "Bob", two);
        let mut cy = ask_at(&mut lobby, "Cy", three);
        lobby.choose(1, Choice::Computer(2, None), &mut Vec::new());
        clock.pass(TOLD);
        turn(&mut lobby, &mut [&mut bob, &mut cy]);
        for entry in [&mut bob, &mut cy] {
            entry.clock(clock.clone());
            entry.take_told();
        }
        // The host goes unheard, though time spent away doesn't count.
        clock.pass(Duration::from_secs(10));
        for _ in 0..3 {
            for entry in [&mut bob, &mut cy] {
                assert_eq!(entry.listen(), Ok(None));
                assert!(!entry.host_lost());
            }
            clock.pass(Duration::from_secs(1));
        }
        for entry in [&mut bob, &mut cy] {
            assert_eq!(entry.listen(), Ok(None));
            assert!(entry.host_lost());
        }
        let staging = bob.staging().clone();
        let (ours, theirs) = pair();
        let mut taken = Lobby::take_charge(staging, "sesame".into(), 2, ours, true);
        taken.clock(clock.clone());
        bob.follow(theirs);
        let mut dial = Dial(None, Vec::new());
        let mut succession = Succession::begin(3, &cy, clock.now());
        succession.turn(clock.now(), &mut cy, &mut dial);
        succession.turn(clock.now(), &mut cy, &mut dial);
        taken.greet(dial.0.take().unwrap().at(three));
        assert_eq!(taken.seat(), [Ok(3)]);
        assert!(succession.turn(clock.now(), &mut cy, &mut dial));
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        (lobby, host, taken, bob, cy)
    }

    #[test]
    fn a_lost_host_holds_the_game_until_whoever_is_in_charge_drops_it() {
        let (_lobby, _host, mut taken, mut bob, mut cy) = held();
        for entry in [&mut bob, &mut cy] {
            // Nothing has changed yet.
            assert_eq!(entry.take_succeeded(), []);
            assert!(entry.take_left().is_empty());
            assert!(!entry.staging().slots.is_open(2));
            let status = entry.status().expect("held");
            let stood: Vec<_> = (status.seats.iter())
                .map(|s| (s.client, s.host, s.standing))
                .collect();
            assert_eq!(
                stood,
                [
                    (1, false, Standing::Disconnected),
                    (2, true, Standing::Ok),
                    (3, false, Standing::Ok)
                ]
            );
            assert!(status.held);
        }
        // What's done on the lobby screen waits; the dialog's chat doesn't.
        cy.choose(Choice::Side(Some(1))).unwrap();
        cy.say_to(Hearers::All, "later".into()).unwrap();
        cy.say("now".into()).unwrap();
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        let said: Vec<_> = bob.take_said().into_iter().map(|s| s.words).collect();
        assert_eq!(said, ["now"]);
        assert_eq!(bob.staging().guest(3).unwrap().side, None);
        // Cy's vote is only counted.
        cy.vote(true).unwrap();
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        let status = bob.status().unwrap();
        assert_eq!((status.votes, status.needed), (1, 2));
        assert!(bob.take_succeeded().is_empty());
        // Bob's drops the old host, taking over as Bob leaving did.
        bob.vote(true).unwrap();
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        for entry in [&mut bob, &mut cy] {
            assert_eq!(entry.take_succeeded(), [2]);
            let left: Vec<_> = entry.take_left().into_iter().map(|g| g.name).collect();
            assert_eq!(left, ["Host"]);
            assert!(entry.take_told().contains(&Told::NotPublic));
            assert!(entry.staging().slots.is_open(2));
            assert_eq!(entry.status(), None);
            // Then what waited.
            assert_eq!(entry.staging().guest(3).unwrap().side, Some(1));
            let said: Vec<_> = entry.take_said().into_iter().map(|s| s.words).collect();
            assert!(said.ends_with(&["later".to_string()]));
        }
        assert!(!taken.held());
    }

    #[test]
    fn one_not_yet_following_when_the_hold_ends_goes_with_the_old_host() {
        let (_lobby, _host, mut taken, mut bob, cy) = held();
        drop(cy.into_link());
        turn(&mut taken, &mut [&mut bob]);
        let status = bob.status().unwrap();
        assert_eq!(status.seats[2].standing, Standing::Disconnected);
        bob.vote(true).unwrap();
        turn(&mut taken, &mut [&mut bob]);
        let left: Vec<_> = bob.take_left().into_iter().map(|g| g.name).collect();
        assert_eq!(left, ["Host", "Cy"]);
        assert_eq!(taken.staging().guests.len(), 1);
    }

    #[test]
    fn a_lost_host_heard_from_again_takes_the_game_back_as_it_stood() {
        let (mut lobby, mut host, mut taken, mut bob, mut cy) = held();
        cy.choose(Choice::Side(Some(1))).unwrap();
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        lobby.turn();
        for entry in [&mut bob, &mut cy] {
            assert_eq!(entry.listen(), Ok(None));
            assert!(entry.take_back());
            assert_eq!(entry.status(), None);
            assert!(!entry.host_lost());
        }
        drop(taken);
        // Nothing they asked for in the hold happened, and the old host
        // hears from them again.
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut cy]);
        assert_eq!(bob.staging().guest(3).unwrap().side, None);
        cy.choose(Choice::Side(Some(1))).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut cy]);
        assert_eq!(bob.staging().guest(3).unwrap().side, Some(1));
        assert!(bob.take_succeeded().is_empty() && bob.take_left().is_empty());
    }

    #[test]
    fn a_countdown_under_way_when_the_host_is_lost_stands_for_good() {
        let (mut lobby, mut host, clock) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(1))).unwrap();
        bob.choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        bob.choose(Choice::Ready(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.choose(Choice::Launch(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        clock.pass(Duration::from_secs(1));
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let left = bob.staging().countdown;
        assert!(left.is_some_and(|left| left < COUNTDOWN));
        let (ours, theirs) = pair();
        let mut taken = Lobby::take_charge(bob.staging().clone(), "".into(), 2, ours, true);
        taken.clock(clock.clone());
        bob.follow(theirs);
        bob.vote(true).unwrap();
        turn(&mut taken, &mut [&mut bob]);
        assert!(bob.take_succeeded() == [2] && !taken.held());
        // It neither counts on, nor stops for anyone, nor for Abort.
        bob.choose(Choice::Launch(false)).unwrap();
        for _ in 0..10 {
            clock.pass(Duration::from_secs(1));
            assert!(!turn(&mut taken, &mut [&mut bob]));
        }
        assert_eq!(bob.staging().countdown, left);
    }

    #[test]
    fn the_best_ranked_person_left_takes_over_from_a_host_that_goes() {
        use crate::succession::{Follower, Succession};
        let (mut lobby, entry, clock) = hosted();
        let (two, three) = (([10, 0, 0, 2], 1).into(), ([10, 0, 0, 3], 1).into());
        let mut bob = ask_at(&mut lobby, "Bob", two);
        let mut cy = ask_at(&mut lobby, "Cy", three);
        lobby.choose(1, Choice::Computer(2, None), &mut Vec::new());
        turn(&mut lobby, &mut [&mut bob, &mut cy]);
        // Everyone knows where everyone else is.
        let at: Vec<_> = cy.machines().iter().map(|m| (m.client, m.at)).collect();
        assert_eq!(at, [(2, two), (3, three)]);
        drop((lobby, entry));
        assert_eq!(bob.listen(), Err(NotJoined::Lost));
        assert_eq!(cy.listen(), Err(NotJoined::Lost));
        // Bob ranks first of those left, and takes over.
        let succession: Succession<Local> = Succession::begin(2, &bob, clock.now());
        assert!(succession.settled());
        let staging = bob.staging().clone();
        let (ours, theirs) = pair();
        let mut taken = Lobby::take_charge(staging, "sesame".into(), 2, ours, false);
        bob.follow(theirs);
        assert!(taken.successor());
        // Cy offers to follow Bob, and does.
        let mut dial = Dial(None, Vec::new());
        let mut succession = Succession::begin(3, &cy, clock.now());
        // It dials, then offers once it's through.
        assert!(!succession.turn(clock.now(), &mut cy, &mut dial));
        assert!(!succession.turn(clock.now(), &mut cy, &mut dial));
        taken.greet(dial.0.take().unwrap().at(three));
        assert_eq!(taken.seat(), [Ok(3)]);
        assert!(succession.turn(clock.now(), &mut cy, &mut dial));
        assert_eq!(succession.leader(), Some(2));
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        for entry in [&mut bob, &mut cy] {
            assert_eq!(entry.take_succeeded(), [2]);
            let left = entry.take_left();
            assert_eq!(
                left.iter().map(|g| &g.name[..]).collect::<Vec<_>>(),
                ["Host"]
            );
            assert!(entry.take_told().contains(&Told::NotPublic));
            let guests = &entry.staging().guests;
            let hosts: Vec<_> = guests.iter().map(|g| (g.client, g.host)).collect();
            assert_eq!(hosts, [(2, true), (3, false)]);
            // The old host's computer player went with it.
            assert!(entry.staging().slots.is_open(2));
            assert!(!Follower::<Local>::present(&*entry, 1));
        }
        // It neither launches nor lets anyone new in.
        bob.choose(Choice::Launch(true)).unwrap();
        turn(&mut taken, &mut [&mut bob, &mut cy]);
        assert_eq!(bob.take_told(), [Told::NotPublic]);
        assert_eq!(taken.staging().countdown, None);
        assert_eq!(
            ask(&mut taken, "Dee", "sesame").err(),
            Some(NotJoined::Refused(Refusal::NotOriginal))
        );
    }

    #[test]
    fn people_come_in_with_the_password_while_there_is_room_each_named_unlike_the_rest() {
        let (mut lobby, mut host, _) = hosted();
        let refused = |r| Err::<(), _>(NotJoined::Refused(r));
        assert_eq!(
            ask(&mut lobby, "Bob", "").err(),
            refused(Refusal::Password).err()
        );
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        let mut other = ask(&mut lobby, "Bob", "sesame").unwrap();
        assert_eq!((bob.name(), other.name()), ("Bob", "Bob (1)"));
        assert_eq!(
            ask(&mut lobby, "Carol", "sesame").err(),
            refused(Refusal::Full).err()
        );
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut other]);
        let names: Vec<_> = other.staging().guests.iter().map(|g| &g.name).collect();
        assert_eq!(names, ["Host", "Bob", "Bob (1)"]);
        assert!(other.staging().guests[0].host && other.staging().locked);
        let joined = [Told::Joined("Bob".into()), Told::Joined("Bob (1)".into())];
        assert_eq!(host.take_told(), joined);
    }

    #[test]
    fn an_install_unlike_the_hosts_is_refused_its_version_before_the_password() {
        let (mut lobby, _host, _) = hosted();
        let refused = |r| Some(NotJoined::Refused(r));
        let other = |change: fn(&mut Install)| {
            let mut install = Install::default();
            change(&mut install);
            install
        };
        let version = other(|i| i.version = "1.0.4.0".into());
        let game = other(|i| i.game = "K2".into());
        let sources = other(|i| i.sources = vec![("data/".into(), 0)]);
        let mods = other(|i| i.mods = vec!["mine".into()]);
        let data = other(|i| i.data = 1);
        let mut ask = |password, install| ask_from(&mut lobby, "Bob", password, install).err();
        assert_eq!(ask("", version.clone()), refused(Refusal::Version));
        assert_eq!(ask("sesame", game), refused(Refusal::Version));
        assert_eq!(ask("", sources.clone()), refused(Refusal::Password));
        assert_eq!(ask("sesame", sources), refused(Refusal::Sources));
        assert_eq!(ask("sesame", mods), refused(Refusal::Mods));
        assert_eq!(ask("sesame", data), refused(Refusal::Data));
        assert_eq!(ask("sesame", Install::default()), None);
    }

    #[test]
    fn the_host_alone_changes_the_games_settings_which_bind_only_those_coming_in() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        bob.take_told();
        bob.choose(Choice::GameName("Bob's".into())).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert!(matches!(
            bob.take_told()[..],
            [Told::Refused {
                choice: Choice::GameName(_),
                ..
            }]
        ));
        for choice in [
            Choice::GameName(String::new()),
            Choice::Password("open sesame".into()),
            Choice::Most(1),
            Choice::Observers(false),
        ] {
            host.choose(choice).unwrap();
        }
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        // Taken as typed, and no one already in goes.
        let staging = bob.staging();
        assert_eq!(staging.name, "");
        assert!(staging.locked && !staging.observers);
        assert_eq!((staging.most, staging.guests.len()), (1, 2));
        assert_eq!(bob.take_told(), []);
        // Joiners need the new password, and find it full.
        let refused = |r| Some(NotJoined::Refused(r));
        assert_eq!(
            ask(&mut lobby, "Al", "sesame").err(),
            refused(Refusal::Password)
        );
        assert_eq!(
            ask(&mut lobby, "Al", "open sesame").err(),
            refused(Refusal::Full)
        );
        host.choose(Choice::Password(String::new())).unwrap();
        host.choose(Choice::Most(3)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert!(!bob.staging().locked);
        assert!(ask(&mut lobby, "Al", "").is_ok());
    }

    #[test]
    fn a_rename_is_told_to_everyone_and_numbered_if_taken() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.take_told();
        bob.take_told();
        // Trimmed, and numbered as whoever runs the host goes by it.
        bob.choose(Choice::Name("  Host ".into())).unwrap();
        // One that makes no name, or the name they go by, changes nothing.
        bob.choose(Choice::Name("   ".into())).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        bob.choose(Choice::Name("Host (1)".into())).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.name(), "Host (1)");
        let renamed = Told::Renamed("Bob".into(), "Host (1)".into());
        assert_eq!(host.take_told(), [renamed]);
        let told = bob.take_told();
        assert_eq!(told.len(), 2);
        assert!(matches!(
            told[1],
            Told::Refused {
                choice: Choice::Name(_),
                ..
            }
        ));
        // Whoever runs the host is numbered too, never the other.
        host.choose(Choice::Name("Host (1)".into())).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(host.name(), "Host (1) (1)");
        assert_eq!(bob.name(), "Host (1)");
    }

    #[test]
    fn without_observers_a_game_is_full_once_its_sides_are_taken() {
        let mut lobby = Lobby::new(
            Staging {
                observers: false,
                ..staging()
            },
            String::new(),
        );
        let (ours, mut host) = pair();
        lobby.admit(ours, "Host", "").unwrap();
        let mut bob = ask(&mut lobby, "Bob", "").unwrap();
        bob.choose(Choice::Side(Some(1))).unwrap();
        // Nor may anyone stop playing to watch.
        bob.choose(Choice::Side(None)).unwrap();
        host.send(encode(&ToHost::Choose(Choice::Side(Some(2)))))
            .unwrap();
        lobby.turn();
        assert_eq!(lobby.staging().guest(2).unwrap().side, Some(1));
        let refused = |r| Err::<(), _>(NotJoined::Refused(r));
        assert_eq!(
            ask(&mut lobby, "Carol", "").err(),
            refused(Refusal::Full).err()
        );
    }

    #[test]
    fn newcomers_take_a_free_side_and_free_it_and_their_computer_players_on_leaving() {
        let mut lobby = Lobby::new(
            Staging {
                observers: false,
                most: 2,
                ..staging()
            },
            String::new(),
        );
        let (ours, mut host) = pair();
        lobby.admit(ours, "Host", "").unwrap();
        host.send(encode(&ToHost::Choose(Choice::Computer(1, None))))
            .unwrap();
        lobby.turn();
        // Not the computer player's.
        let mut bob = ask(&mut lobby, "Bob", "").unwrap();
        assert_eq!(lobby.staging().guest(2).unwrap().side, Some(2));
        assert!(!lobby.staging().room());
        bob.choose(Choice::Nation(2, Some(Id::from("usa"))))
            .unwrap();
        lobby.turn();
        assert_eq!(lobby.staging().slots.nations.len(), 1);
        host.send(encode(&ToHost::Choose(Choice::Open(1)))).unwrap();
        lobby.turn();
        bob.choose(Choice::Computer(1, None)).unwrap();
        lobby.turn();
        assert_eq!(lobby.staging().owner(1), Some(2));
        bob.leave();
        lobby.turn();
        let staging = lobby.staging();
        assert!(staging.slots.nations.is_empty() && staging.slots.owners.is_empty());
        assert!(staging.slots.is_open(1) && staging.slots.is_open(2));
    }

    #[test]
    fn each_makes_their_own_choices_and_the_host_the_game_s() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        bob.choose(Choice::Nation(2, Some(Id::from("usa"))))
            .unwrap();
        // Not the host's to choose, nor a side someone else takes.
        let free_for_all = Choice::Preset {
            preset: Preset::free_for_all(2),
            sides: vec![1, 2],
        };
        bob.choose(free_for_all.clone()).unwrap();
        bob.choose(Choice::Nation(1, Some(Id::from("usa"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.choose(Choice::Side(Some(2))).unwrap();
        host.choose(Choice::Nation(2, Some(Id::from("japan"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.guest(2).unwrap().side, Some(2));
        assert_eq!(staging.guest(1).unwrap().side, None);
        assert_eq!(staging.preset, Preset::Custom);
        assert_eq!(staging.slots.nations, [(2, Id::from("usa"))].into());
        let refused = |choice| Told::Refused {
            choice,
            counting: false,
        };
        let told = bob.take_told();
        assert!(told.contains(&refused(free_for_all)));
        assert_eq!(host.take_told().len(), 3);
        // Nothing is chosen for an open side but who holds it.
        host.choose(Choice::Nation(1, Some(Id::from("japan"))))
            .unwrap();
        host.choose(Choice::Handicap(1, Some(Id::from("easy"))))
            .unwrap();
        // A computer player belongs to the machine that put it there,
        // which makes its choices.
        host.choose(Choice::Computer(1, Some(Id::from("konev_sai"))))
            .unwrap();
        host.choose(Choice::Nation(1, Some(Id::from("japan"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        bob.choose(Choice::Computer(1, None)).unwrap();
        bob.choose(Choice::Handicap(1, Some(Id::from("easy"))))
            .unwrap();
        bob.choose(Choice::Side(Some(1))).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.slots.computers, [(1, Id::from("konev_sai"))].into());
        assert!(staging.slots.handicaps.is_empty());
        assert_eq!(staging.guest(2).unwrap().side, Some(2));
        assert_eq!(staging.owner(1), Some(1));
        let refusals = bob.take_told();
        assert_eq!(refusals.len(), 3);
        // Whoever runs the host puts out anyone's, and anyone may put
        // their own on an open side.
        host.choose(Choice::Open(1)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        bob.choose(Choice::Computer(1, Some(Id::from("rommel_sai"))))
            .unwrap();
        bob.choose(Choice::Nation(1, Some(Id::from("japan"))))
            .unwrap();
        bob.choose(Choice::Handicap(1, Some(Id::from("easy"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().owner(1), Some(2));
        assert!(bob.take_told().is_empty());
        // The host's choices for it are refused, as were those for the
        // open side.
        host.choose(Choice::Nation(1, Some(Id::from("usa"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(host.take_told().len(), 3);
        // Taking their own computer player's side trades places with it,
        // each keeping their own nation, and it its handicap, profile and
        // machine.
        bob.choose(Choice::Side(Some(1))).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.slots.handicaps, [(2, Id::from("easy"))].into());
        assert_eq!(
            staging.slots.computers,
            [(2, Id::from("rommel_sai"))].into()
        );
        let nations = [(1, Id::from("usa")), (2, Id::from("japan"))];
        assert_eq!(staging.slots.nations, nations.into());
        assert_eq!(staging.slots.owners, [(2, 2)].into());
        // Left for nobody, a side has nothing chosen.
        bob.choose(Choice::Open(2)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.slots.nations, [(1, Id::from("usa"))].into());
        assert!(staging.slots.is_open(2) && staging.slots.computers.is_empty());
        assert!(staging.slots.owners.is_empty());
        // A new map's sides are chosen afresh.
        let map = Choice::Map {
            map: "hills".into(),
            random: None,
            saved: false,
            preset: Preset::Custom,
            sides: vec![1, 2],
            rules: night(),
            seats: [(2, 1)].into(),
            slots: Box::new(Slots::left_open(&[2])),
        };
        host.choose(map).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        // Bob keeps a side the new map has too, still his.
        assert_eq!(
            (staging.map.as_str(), staging.guest(2).unwrap().side),
            ("hills", Some(1))
        );
        assert!(!staging.slots.is_open(1));
        assert!(staging.slots.nations.is_empty());
        assert_eq!(staging.rules, night());
        assert!(staging.slots.is_open(2));
        // Changing only the rules keeps what's chosen for the sides.
        host.choose(Choice::Computer(2, None)).unwrap();
        host.choose(Choice::Nation(2, Some(Id::from("usa"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let dusk: RuleValues = [("Sun".into(), "sun_dusk".into())].into();
        host.choose(Choice::Rules(dusk.clone())).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.slots.nations, [(2, Id::from("usa"))].into());
        assert_eq!(staging.rules, dusk);
        // A random map reaches everyone as the host settled it.
        let random = tgmap::RandomMap {
            setup: Id::from("rmc_france"),
            size: [384.0, 384.0],
            terrain: vec![1.5, 2.0],
            groups: Default::default(),
        };
        host.choose(Choice::Map {
            map: "France".into(),
            random: Some(random.clone()),
            saved: false,
            preset: Preset::Custom,
            sides: vec![1, 2],
            rules: RuleValues::new(),
            seats: BTreeMap::new(),
            slots: Box::new(Slots::left_open(&[1, 2])),
        })
        .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().random, Some(random.clone()));
        // Another of the same type keeps what's chosen for its sides.
        host.choose(Choice::Computer(2, None)).unwrap();
        host.choose(Choice::Nation(2, Some(Id::from("usa"))))
            .unwrap();
        let resized = tgmap::RandomMap {
            size: [448.0, 448.0],
            ..random.clone()
        };
        host.choose(Choice::Random(Some(resized.clone()), dusk.clone()))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.random, Some(resized));
        assert_eq!(staging.rules, dusk);
        assert_eq!(staging.slots.nations, [(2, Id::from("usa"))].into());
        // One of another type has to come as a new map.
        let other = tgmap::RandomMap {
            setup: Id::from("rmc_india"),
            ..random
        };
        assert!(
            !lobby
                .staging()
                .allows(1, &Choice::Random(Some(other), dusk))
        );
    }

    #[test]
    fn launching_asks_everyone_to_be_ready_until_they_are_then_counts_down() {
        let (mut lobby, mut host, clock) = hosted();
        lobby.count_down_from(2);
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(1))).unwrap();
        // Not ready without the map.
        bob.choose(Choice::Ready(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert!(!bob.staging().guest(2).unwrap().ready);
        bob.choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        host.take_told();
        host.choose(Choice::Launch(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().countdown, None);
        assert_eq!(host.take_told(), [Told::AskedReady]);
        bob.choose(Choice::Ready(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.choose(Choice::Launch(true)).unwrap();
        assert!(!turn(&mut lobby, &mut [&mut host, &mut bob]));
        assert_eq!(bob.staging().countdown, Some(2));
        assert_eq!(host.take_told(), [Told::Counting, Told::Count(2)]);
        // Nothing is chosen while it counts down but whether to be ready.
        bob.choose(Choice::Side(Some(2))).unwrap();
        clock.pass(Duration::from_secs(1));
        assert!(!turn(&mut lobby, &mut [&mut host, &mut bob]));
        assert_eq!(bob.staging().countdown, Some(1));
        assert_eq!(bob.staging().guest(2).unwrap().side, Some(1));
        let refused = Told::Refused {
            choice: Choice::Side(Some(2)),
            counting: true,
        };
        assert!(bob.take_told().contains(&refused));
        assert_eq!(host.take_told(), [Told::Count(1)]);
        clock.pass(Duration::from_secs(1));
        assert!(lobby.turn());
        bob.listen().unwrap();
        // No nought.
        assert!(bob.take_told().is_empty());
    }

    #[test]
    fn someone_watching_holds_up_launching_until_they_have_the_map() {
        let (mut lobby, mut host, _) = hosted();
        lobby.count_down_from(2);
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(None)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.take_told();
        host.choose(Choice::Launch(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().countdown, None);
        assert_eq!(host.take_told(), [Told::AskedReady]);
        // Once it's there they needn't say they're ready.
        bob.choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.choose(Choice::Launch(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().countdown, Some(2));
    }

    #[test]
    fn a_machine_without_the_map_is_sent_it_once_showing_everyone_its_share() {
        let (mut lobby, mut host, _) = hosted();
        let map: Vec<u8> = (0..600_000u32).map(|i| (i % 253) as u8).collect();
        let kept = map.clone();
        lobby.files_from(move |name, _| (name == "field").then(|| kept.clone()));
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(1))).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().sum, Some(crate::sum(&map)));
        bob.choose(Choice::Holds("field".into(), Holding::Missing))
            .unwrap();
        lobby.turn();
        // The host's word of how much has come shows on Bob's slot for
        // everyone, then gives way to his having it once it has all come.
        let mut shares = Vec::new();
        let received = loop {
            bob.listen().unwrap();
            host.listen().unwrap();
            shares.extend(host.staging().guest(2).unwrap().receiving);
            if let Some(received) = bob.take_received() {
                break received;
            }
            lobby.turn();
        };
        assert_eq!(received, ("field".to_string(), map));
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        shares.extend(host.staging().guest(2).unwrap().receiving);
        assert!(shares.windows(2).all(|w| w[0] <= w[1]) && shares.len() > 2);
        assert_eq!((shares[0], shares.last()), (0, Some(&100)));
        assert!(!host.staging().guest(2).unwrap().holds);
        bob.choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let bobs = host.staging().guest(2).unwrap();
        assert!(bobs.holds && bobs.receiving.is_none());
        // Still without it, he isn't sent it again.
        bob.choose(Choice::Holds("field".into(), Holding::Missing))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let bobs = host.staging().guest(2).unwrap();
        assert!(!bobs.holds && bobs.receiving.is_none());
        assert_eq!(bob.take_received(), None);
    }

    #[test]
    fn nothing_is_sent_of_a_map_the_host_has_not_or_whose_name_climbs_out() {
        for (map, random) in [("hills", None), ("../field", None), ("field", Some(()))] {
            let (mut lobby, mut host, _) = hosted();
            lobby.files_from(|name, _| (name != "hills").then(|| vec![1, 2, 3]));
            let random = random.map(|_| tgmap::RandomMap {
                setup: Id::from("rmc_france"),
                size: [384.0, 384.0],
                terrain: Vec::new(),
                groups: Default::default(),
            });
            host.choose(Choice::Map {
                map: map.into(),
                random,
                saved: false,
                preset: Preset::default(),
                sides: vec![1, 2],
                rules: RuleValues::default(),
                seats: BTreeMap::new(),
                slots: Box::new(Slots::left_open(&[1, 2])),
            })
            .unwrap();
            let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
            turn(&mut lobby, &mut [&mut host, &mut bob]);
            assert_eq!(bob.staging().sum, None, "{map}");
            bob.choose(Choice::Holds(map.into(), Holding::Missing))
                .unwrap();
            for _ in 0..3 {
                turn(&mut lobby, &mut [&mut host, &mut bob]);
            }
            assert_eq!(host.staging().guest(2).unwrap().receiving, None, "{map}");
        }
    }

    #[test]
    fn a_new_map_stops_what_was_being_sent_of_the_old() {
        let (mut lobby, mut host, _) = hosted();
        lobby.files_from(|_, _| Some(vec![7; 1_000_000]));
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Holds("field".into(), Holding::Missing))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(host.staging().guest(2).unwrap().receiving, Some(0));
        host.choose(Choice::Map {
            map: "hills".into(),
            random: None,
            saved: false,
            preset: Preset::default(),
            sides: vec![1, 2],
            rules: RuleValues::default(),
            seats: BTreeMap::new(),
            slots: Box::new(Slots::left_open(&[1, 2])),
        })
        .unwrap();
        for _ in 0..3 {
            turn(&mut lobby, &mut [&mut host, &mut bob]);
        }
        assert_eq!(host.staging().guest(2).unwrap().receiving, None);
        assert_eq!(bob.take_received(), None);
    }

    #[test]
    fn the_countdown_stops_when_the_host_aborts_someone_unreadies_or_anyone_goes() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        let mut carol = ask(&mut lobby, "Carol", "sesame").unwrap();
        carol
            .choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        bob.choose(Choice::Side(Some(1))).unwrap();
        bob.choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        bob.choose(Choice::Ready(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let count = |host: &mut Entry<Local>, lobby: &mut Lobby<Local>, bob: &mut Entry<Local>| {
            host.choose(Choice::Launch(true)).unwrap();
            turn(lobby, &mut [host, bob]);
            assert!(bob.staging().countdown.is_some());
            host.take_told();
        };
        count(&mut host, &mut lobby, &mut bob);
        host.choose(Choice::Launch(false)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(host.take_told(), [Told::Aborted]);
        count(&mut host, &mut lobby, &mut bob);
        bob.choose(Choice::Ready(false)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(host.take_told(), [Told::Aborted]);
        bob.choose(Choice::Ready(true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        count(&mut host, &mut lobby, &mut bob);
        // Nobody comes in while it counts down.
        let refused = |r| Err::<(), _>(NotJoined::Refused(r));
        assert_eq!(
            ask(&mut lobby, "Dan", "sesame").err(),
            refused(Refusal::Begun).err()
        );
        carol.leave();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(host.take_told(), [Told::Aborted]);
        assert_eq!(bob.staging().countdown, None);
        // Nor does it start for someone going in the same turn.
        host.choose(Choice::Launch(true)).unwrap();
        bob.leave();
        turn(&mut lobby, &mut [&mut host]);
        assert_eq!(host.staging().countdown, None);
    }

    #[test]
    fn a_new_map_or_team_setup_takes_people_off_sides_it_leaves_out() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        bob.choose(Choice::Nation(2, Some(Id::from("usa"))))
            .unwrap();
        bob.choose(Choice::Holds("field".into(), Holding::Same))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let narrower = Choice::Preset {
            preset: Preset::free_for_all(2),
            sides: vec![1],
        };
        host.choose(narrower).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!(bob.staging().guest(2).unwrap().side, None);
        // What was chosen for the side left out goes with it.
        assert!(bob.staging().slots.nations.is_empty());
        // A new map has to be had afresh, but for by the host.
        let map = Choice::Map {
            map: "hills".into(),
            random: None,
            saved: false,
            preset: Preset::Custom,
            sides: vec![1, 2],
            rules: RuleValues::new(),
            seats: BTreeMap::new(),
            slots: Box::new(Slots::left_open(&[1, 2])),
        };
        host.choose(map).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert!(staging.guest(1).unwrap().holds && !staging.guest(2).unwrap().holds);
    }

    #[test]
    fn a_computer_player_on_a_side_left_out_is_nobodys_but_the_hosts() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        bob.choose(Choice::Computer(1, None)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert!(bob.staging().owns(2, 1));
        let narrower = Choice::Preset {
            preset: Preset::free_for_all(2),
            sides: vec![2],
        };
        host.choose(narrower).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert!(staging.slots.owners.is_empty() && !staging.slots.is_open(1));
        assert_eq!(staging.guest(2).unwrap().side, Some(2));
    }

    #[test]
    fn people_on_sides_trade_them_by_offer_each_taking_their_nation() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        let mut carol = ask(&mut lobby, "Carol", "sesame").unwrap();
        host.choose(Choice::Side(Some(1))).unwrap();
        host.choose(Choice::Nation(1, Some(Id::from("usa"))))
            .unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        bob.choose(Choice::Nation(2, Some(Id::from("japan"))))
            .unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        for entry in [&mut host, &mut bob, &mut carol] {
            entry.take_told();
        }
        // Two offering to each other leaves both standing; either may
        // withdraw their own.
        bob.choose(Choice::Offer(1, true)).unwrap();
        host.choose(Choice::Offer(2, true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        assert_eq!(carol.staging().offers, [(1, 2), (2, 1)].into());
        assert!(carol.staging().offered(1, 2));
        bob.choose(Choice::Offer(1, false)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        assert_eq!(carol.staging().offers, [(1, 2)].into());
        // Not with someone watching, nor by them, nor answering what
        // wasn't offered.
        bob.choose(Choice::Offer(3, true)).unwrap();
        carol.choose(Choice::Offer(2, true)).unwrap();
        host.choose(Choice::Answer(2, true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        assert_eq!(bob.take_told().len(), 1);
        assert_eq!(carol.take_told().len(), 1);
        assert_eq!(host.take_told().len(), 1);
        // Accepting trades them at once, and clears what they offered.
        bob.choose(Choice::Answer(1, true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        let staging = carol.staging();
        assert_eq!(staging.guest(1).unwrap().side, Some(2));
        assert_eq!(staging.guest(2).unwrap().side, Some(1));
        let nations = [(1, Id::from("japan")), (2, Id::from("usa"))];
        assert_eq!(staging.slots.nations, nations.into());
        assert!(staging.offers.is_empty());
        // Turned down, or by one who goes, an offer is gone.
        host.choose(Choice::Offer(2, true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        bob.choose(Choice::Answer(1, false)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        assert!(carol.staging().offers.is_empty());
        bob.choose(Choice::Offer(1, true)).unwrap();
        bob.choose(Choice::Side(None)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        assert!(carol.staging().offers.is_empty());
        bob.choose(Choice::Side(Some(1))).unwrap();
        bob.choose(Choice::Offer(1, true)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        assert!(!carol.staging().offers.is_empty());
        bob.leave();
        lobby.turn();
        assert!(lobby.staging().offers.is_empty());
    }

    #[test]
    fn the_host_moves_its_own_computer_players_between_sides() {
        let mut lobby = Lobby::new(
            Staging {
                sides: vec![1, 2, 3],
                slots: Slots::left_open(&[1, 2, 3]),
                ..staging()
            },
            String::new(),
        );
        let (ours, theirs) = pair();
        lobby.admit(ours, "Host", "").unwrap();
        let mut host = entered(theirs);
        let mut bob = ask(&mut lobby, "Bob", "").unwrap();
        host.choose(Choice::Computer(1, Some(Id::from("konev_sai"))))
            .unwrap();
        host.choose(Choice::Nation(1, Some(Id::from("rus"))))
            .unwrap();
        bob.choose(Choice::Computer(3, None)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        for entry in [&mut host, &mut bob] {
            entry.take_told();
        }
        // Onto an open side, taking all chosen for it along.
        host.choose(Choice::Shift(1, 2)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let staging = bob.staging();
        assert_eq!(staging.slots.computers, [(2, Id::from("konev_sai"))].into());
        assert_eq!(staging.slots.nations, [(2, Id::from("rus"))].into());
        assert!(staging.slots.is_open(1));
        assert_eq!(staging.owner(2), Some(1));
        // Not another machine's, nor by anyone else.
        host.choose(Choice::Shift(3, 1)).unwrap();
        host.choose(Choice::Shift(2, 3)).unwrap();
        bob.choose(Choice::Shift(3, 1)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        assert_eq!((host.take_told().len(), bob.take_told().len()), (2, 1));
        // Onto another of its own, the two trade places.
        host.choose(Choice::Computer(1, Some(Id::from("rommel_sai"))))
            .unwrap();
        host.choose(Choice::Shift(1, 2)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let computers = [(1, Id::from("konev_sai")), (2, Id::from("rommel_sai"))];
        assert_eq!(bob.staging().slots.computers, computers.into());
        assert_eq!(bob.staging().slots.owners, [(1, 1), (2, 1), (3, 2)].into());
    }

    #[test]
    fn where_nobody_may_watch_a_newcomer_takes_a_free_side() {
        let staging = Staging {
            observers: false,
            ..staging()
        };
        let mut lobby = Lobby::new(staging, String::new());
        let (ours, _host) = pair();
        lobby.admit(ours, "Host", "").unwrap();
        let _bob = ask(&mut lobby, "Bob", "").unwrap();
        assert_eq!(lobby.staging().guest(2).unwrap().side, Some(1));
        assert_eq!(lobby.staging().guest(1).unwrap().side, None);
    }

    #[test]
    fn a_launch_the_host_stops_after_counting_down_does_not_happen() {
        let (mut lobby, mut host, clock) = hosted();
        lobby.count_down_from(1);
        host.choose(Choice::Launch(true)).unwrap();
        lobby.turn();
        clock.pass(Duration::from_secs(1));
        assert!(lobby.turn());
        lobby.stop();
        assert!(!lobby.turn());
        host.listen().unwrap();
        assert_eq!(host.staging().countdown, None);
        assert!(host.take_told().contains(&Told::Aborted));
    }

    #[test]
    fn what_is_said_is_passed_on_and_who_goes_or_is_put_out_is_told() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        let carol = ask(&mut lobby, "Carol", "sesame").unwrap();
        bob.say("hi".into()).unwrap();
        // Everyone is told what's for some, saying who it's for.
        bob.say_to(Hearers::People(vec![1]), "psst".into()).unwrap();
        bob.say_to(Hearers::Team, " ".into()).unwrap();
        carol.leave();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let said = host.take_said();
        assert_eq!(
            (said[0].name.as_str(), said[0].words.as_str()),
            ("Bob", "hi")
        );
        assert_eq!(said.len(), 2);
        assert_eq!(
            (said[1].words.as_str(), &said[1].to),
            ("psst", &Hearers::People(vec![1]))
        );
        assert_eq!(bob.take_said().len(), 2);
        let left = host.take_left();
        assert_eq!((left[0].name.as_str(), left[0].kicked), ("Carol", false));
        // Not whoever runs the host, nor by anyone else.
        bob.choose(Choice::Kick(1)).unwrap();
        host.choose(Choice::Kick(1)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        host.choose(Choice::Kick(2)).unwrap();
        lobby.turn();
        assert_eq!(bob.listen(), Err(NotJoined::Refused(Refusal::Kicked)));
        host.listen().unwrap();
        assert!(host.take_left()[0].kicked);
        assert_eq!(host.staging().guests.len(), 1);
    }

    #[test]
    fn at_launch_everyone_is_handed_on_to_play_the_side_they_took() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        bob.choose(Choice::Computer(1, None)).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let sides = tgsim::Sides {
            players: (1..=2)
                .map(|id| crate::testing::player(id, false, true))
                .collect(),
            ..Default::default()
        };
        let pathing = tgmap::Pathing::uniform(4, tgmap::Domain::Land);
        let world = tgsim::World::from_organizations(sides, pathing, &[]);
        let setup = Setup {
            map: "field".into(),
            seed: 7,
            ..Default::default()
        };
        let mut match_host = lobby.launch(setup.clone(), world.sides.clone());
        assert_eq!(match_host.clients(), 2);
        let theirs = bob.listen().unwrap().expect("launched");
        assert_eq!(
            (theirs.players.as_slice(), &theirs.setup),
            (&[2][..], &setup)
        );
        // With the computer player Bob's machine added, to run there.
        assert_eq!(theirs.computers, [1]);
        let ours = host.listen().unwrap().expect("launched");
        assert!(ours.players.is_empty() && ours.computers.is_empty());
        let mut client = Client::new(bob.into_link());
        client.ready().unwrap();
        let mut ours = Client::new(host.into_link());
        ours.ready().unwrap();
        match_host.wait();
        // Not before its own copy is set up.
        assert!(match_host.waiting());
        match_host.build(world);
        assert!(!match_host.waiting());
    }

    #[test]
    fn a_match_ended_goes_back_to_its_lobby_as_launched_without_those_that_left() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        let mut carol = ask(&mut lobby, "Carol", "sesame").unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        bob.choose(Choice::Ready(true)).unwrap();
        carol.choose(Choice::Side(Some(1))).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        let players = (1..=2).map(|id| crate::testing::player(id, false, true));
        let sides = tgsim::Sides {
            players: players.collect(),
            ..Default::default()
        };
        let pathing = tgmap::Pathing::uniform(4, tgmap::Domain::Land);
        let world = tgsim::World::from_organizations(sides, pathing, &[]);
        let mut match_host = lobby.launch(Setup::default(), world.sides.clone());
        let mut clients = [host, bob, carol].map(|mut entry| {
            entry.listen().unwrap().expect("launched");
            let mut client = Client::new(entry.into_link());
            client.ready().unwrap();
            client
        });
        match_host.wait();
        match_host.build(world.clone());
        // Carol leaves before the end, and the lobby goes on without her.
        clients[2].leave().unwrap();
        match_host.turn();
        let [mut host, mut bob, _] = clients;
        lobby.reopen(match_host.close());
        let mut entries = [&mut host, &mut bob].map(|client| {
            assert_eq!(client.advance(&mut world.clone(), usize::MAX), Err(Lost));
            assert!(client.ended());
            entered(client.swap_link(pair().0))
        });
        assert_eq!(entries.each_ref().map(|e| e.me()), [1, 2]);
        turn(&mut lobby, &mut entries.each_mut());
        let staging = entries[1].staging();
        let guests: Vec<_> = (staging.guests.iter())
            .map(|g| (g.name.as_str(), g.side, g.ready))
            .collect();
        assert_eq!(guests, [("Host", None, false), ("Bob", Some(2), false)]);
        assert!(staging.free(1) && staging.countdown.is_none());
        // Nothing is said of who's back or gone.
        assert_eq!(entries[1].take_told(), []);
        assert_eq!(entries[1].take_left(), []);
    }

    #[test]
    fn one_that_took_over_the_match_takes_everyone_back_to_a_lobby_no_longer_public() {
        let (mut lobby, mut host, _) = hosted();
        let mut bob = ask(&mut lobby, "Bob", "sesame").unwrap();
        // One gone before the launch leaves a gap in the numbering.
        ask(&mut lobby, "Dan", "sesame").unwrap().leave();
        turn(&mut lobby, &mut [&mut host, &mut bob]);
        let mut carol = ask(&mut lobby, "Carol", "sesame").unwrap();
        bob.choose(Choice::Side(Some(2))).unwrap();
        turn(&mut lobby, &mut [&mut host, &mut bob, &mut carol]);
        let staging = bob.staging().clone();
        let sides = tgsim::Sides {
            players: (1..=2)
                .map(|id| crate::testing::player(id, false, true))
                .collect(),
            ..Default::default()
        };
        let pathing = tgmap::Pathing::uniform(4, tgmap::Domain::Land);
        let world = tgsim::World::from_organizations(sides, pathing, &[]);
        let mut match_host = lobby.launch(Setup::default(), world.sides.clone());
        // Each is known in the match as in the game.
        let mut clients = [host, bob, carol].map(|mut entry| {
            let me = entry.me();
            let welcome = entry.listen().unwrap().expect("launched");
            assert_eq!(welcome.client, me);
            let mut client = Client::new(entry.into_link());
            client.ready().unwrap();
            client
        });
        match_host.wait();
        match_host.build(world.clone());
        // Bob ends the match in place of the host, which has gone.
        let back = (match_host.close().into_iter())
            .filter(|&(id, _)| id != 1)
            .collect();
        let mut taken = Lobby::reopen_after_handover(staging, 2, back);
        let [_, bob, carol] = &mut clients;
        let mut entries = [bob, carol].map(|client| {
            assert_eq!(client.advance(&mut world.clone(), usize::MAX), Err(Lost));
            entered(client.swap_link(pair().0))
        });
        turn(&mut taken, &mut entries.each_mut());
        let staging = entries[1].staging();
        let guests: Vec<_> = (staging.guests.iter())
            .map(|g| (g.name.as_str(), g.host, g.side))
            .collect();
        assert_eq!(guests, [("Bob", true, Some(2)), ("Carol", false, None)]);
        assert!(taken.successor());
        for entry in &mut entries {
            assert_eq!(entry.take_told(), [Told::NotPublic]);
            assert_eq!(entry.take_left(), []);
        }
    }

    #[test]
    fn a_name_numbered_past_what_is_typed_is_kept_at_launch() {
        let (mut lobby, mut host, _) = hosted();
        let long = "abcdefghijklmnopqr";
        let first = ask(&mut lobby, long, "sesame").unwrap();
        let mut second = ask(&mut lobby, long, "sesame").unwrap();
        turn(&mut lobby, &mut [&mut host, &mut second]);
        let numbered = format!("{long} (1)");
        assert_eq!(second.staging().guest(3).unwrap().name, numbered);
        first.leave();
        turn(&mut lobby, &mut [&mut host, &mut second]);
        let sides = tgsim::Sides {
            players: vec![crate::testing::player(1, false, true)],
            ..Default::default()
        };
        lobby.launch(Setup::default(), sides);
        assert_eq!(second.listen().unwrap().expect("launched").name, numbered);
    }

    #[test]
    fn someone_connected_who_never_asks_to_come_in_is_let_go() {
        let (mut lobby, _host, clock) = hosted();
        let (ours, _theirs) = pair();
        lobby.greet(ours);
        assert_eq!(lobby.seat(), []);
        clock.pass(crate::door::JOINING);
        assert_eq!(lobby.seat(), [Err(Refusal::Lost)]);
        assert_eq!(lobby.seat(), []);
    }
}
