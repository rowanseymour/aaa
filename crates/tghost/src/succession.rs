//! Settling who takes charge once the host has gone: every machine left
//! takes charge of its own copy at first, then offers to follow each
//! machine ranked above it, the best first, and follows the best that
//! takes it on. Machines rank by when they came in, the earliest first.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tgdata::Install;

use crate::protocol::{Follow, Join, Machine, PROTOCOL, ToClient, decode, encode};
use crate::{Client, Entry, Link, Lost};

/// How much later each machine further down the ranking is first offered
/// to, so that the best is tried first.
pub const PLACE: Duration = Duration::from_millis(500);

/// How often an offer that came to nothing is made again.
pub const AGAIN: Duration = Duration::from_millis(250);

/// How a machine reaches others once its host has gone.
pub trait Reach<L> {
    /// Starts connecting to the machine at `at`.
    fn dial(&mut self, at: SocketAddr);

    /// The links to machines dialled that have connected since this was
    /// last asked, each with where it's to.
    fn dialled(&mut self) -> Vec<(SocketAddr, L)>;
}

/// A machine's end of a game, as settling who takes charge needs it.
pub trait Follower<L> {
    /// Where every other machine is, as the host last said.
    fn machines(&self) -> &[Machine];

    /// What the old host's own client is known as, if it had one.
    fn host(&self) -> Option<u32>;

    /// Whether it heard the old host leave on purpose.
    fn host_left(&self) -> bool;

    /// Whether the client known as `client` is still in the game, as far
    /// as it's been told.
    fn present(&self, client: u32) -> bool;

    /// What it offers the one it would follow.
    fn offer(&self, me: u32) -> Follow;

    /// Has it follow the one at the other end of `link`, which has had
    /// `received` bundles.
    fn follow(&mut self, link: L, received: u64);
}

impl<L: Link> Follower<L> for Client<L> {
    fn machines(&self) -> &[Machine] {
        Client::machines(self)
    }

    fn host(&self) -> Option<u32> {
        Client::host(self)
    }

    fn host_left(&self) -> bool {
        Client::host_left(self)
    }

    fn present(&self, client: u32) -> bool {
        let seats = self.status().map(|s| &s.seats);
        seats.is_none_or(|seats| seats.iter().any(|s| s.client == client))
    }

    fn offer(&self, me: u32) -> Follow {
        Follow {
            client: me,
            asked: self.asked(),
            received: self.received(),
            left: self.host_left(),
        }
    }

    fn follow(&mut self, link: L, received: u64) {
        Client::follow(self, link, received)
    }
}

impl<L: Link> Follower<L> for Entry<L> {
    fn machines(&self) -> &[Machine] {
        Entry::machines(self)
    }

    fn host(&self) -> Option<u32> {
        self.staging()
            .guests
            .iter()
            .find(|g| g.host)
            .map(|g| g.client)
    }

    fn host_left(&self) -> bool {
        false
    }

    fn present(&self, client: u32) -> bool {
        self.staging().guest(client).is_some()
    }

    fn offer(&self, me: u32) -> Follow {
        Follow {
            client: me,
            asked: 0,
            received: 0,
            left: false,
        }
    }

    fn follow(&mut self, link: L, _: u64) {
        Entry::follow(self, link)
    }
}

/// A machine ranked above this one that it may yet follow.
struct Above<L> {
    client: u32,
    at: SocketAddr,
    /// When it's first to be offered to.
    from: Instant,
    /// When it was last dialled, and the link to it once that's connected.
    dialled: Option<Instant>,
    link: Option<L>,
}

/// A machine's part in settling who takes charge once its host has gone.
pub struct Succession<L> {
    /// What the old host knew this machine as.
    me: u32,
    above: Vec<Above<L>>,
    /// The machine it follows, once it's found one to, and where.
    leader: Option<(u32, SocketAddr)>,
    /// Whether it heard the old host leave on purpose, which it has
    /// forgotten once it follows anyone, itself included.
    left: bool,
}

impl<L: Link> Succession<L> {
    /// Begins settling, at `now`, for the machine whose `client` has found
    /// its host gone and which the host knew as `me`: offering to follow
    /// every other machine the host said of that's ranked above it.
    pub fn begin(me: u32, client: &impl Follower<L>, now: Instant) -> Succession<L> {
        let mut above: Vec<_> = (client.machines().iter())
            .filter(|m| m.client < me && Some(m.client) != client.host())
            .map(|m| (m.client, m.at))
            .collect();
        above.sort_unstable();
        let above = (above.into_iter().enumerate())
            .map(|(place, (client, at))| Above {
                client,
                at,
                from: now + PLACE * place as u32,
                dialled: None,
                link: None,
            })
            .collect();
        Succession {
            me,
            above,
            leader: None,
            left: client.host_left(),
        }
    }

    /// The machine it follows, if it's found one.
    pub fn leader(&self) -> Option<u32> {
        self.leader.map(|(client, _)| client)
    }

    /// Where the machine it follows is, if it's found one.
    pub fn leader_at(&self) -> Option<SocketAddr> {
        self.leader.map(|(_, at)| at)
    }

    /// Whether there's no machine left that it might yet follow in place
    /// of the one it does, or of taking charge itself.
    pub fn settled(&self) -> bool {
        self.above.is_empty()
    }

    /// Goes on settling at `now`, reaching others by `reach`: offers to
    /// follow those due to be offered to, and has `client` follow the best
    /// that's taken it on, if that's better than the one it follows.
    /// Whether it's begun following another, when the machine should let
    /// go of any charge it took.
    pub fn turn(
        &mut self,
        now: Instant,
        client: &mut impl Follower<L>,
        reach: &mut dyn Reach<L>,
    ) -> bool {
        // Those since dropped are no longer waited on.
        self.above.retain(|a| client.present(a.client));
        for (at, mut link) in reach.dialled() {
            let Some(above) = self
                .above
                .iter_mut()
                .find(|a| a.at == at && a.link.is_none())
            else {
                continue;
            };
            let follow = Join {
                protocol: PROTOCOL,
                players: Vec::new(),
                name: String::new(),
                password: String::new(),
                install: Install::default(),
                follow: Some(Follow {
                    left: self.left,
                    ..client.offer(self.me)
                }),
            };
            if link.send(encode(&follow)).is_ok() {
                above.link = Some(link);
            }
        }
        let mut followed = None;
        for above in &mut self.above {
            let Some(link) = &mut above.link else {
                let due = above.dialled.is_none_or(|d| now >= d + AGAIN);
                if now >= above.from && due {
                    above.dialled = Some(now);
                    reach.dial(above.at);
                }
                continue;
            };
            match link.receive() {
                Ok(None) => {}
                Ok(Some(message)) => match decode(&message) {
                    Some(ToClient::Leading { received }) => {
                        followed = Some((above.client, received));
                        break;
                    }
                    // Not in charge, or not taking it on: tried again.
                    _ => above.link = None,
                },
                Err(Lost) => above.link = None,
            }
        }
        let Some((leader, received)) = followed else {
            return false;
        };
        let at = self.above.iter().position(|a| a.client == leader);
        let at = at.expect("the one followed is one offered to");
        let link = self.above[at].link.take().expect("it answered");
        self.leader = Some((leader, self.above[at].at));
        // Only those ranked above the one it follows are still worth it.
        self.above.truncate(at);
        client.follow(link, received);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use tgsim::World;

    use super::*;
    use crate::host::tests::{fresh, go, setup};
    use crate::protocol::{Gone, Standing};
    use crate::{Clock, Host, Local, Refusal, Setup, pair};

    type Line = Box<dyn Link + Send>;

    /// Where each machine of a test can be reached, by address: the links
    /// to it from those that have dialled it, while it can be reached.
    #[derive(Clone, Default)]
    struct Switchboard(Arc<Mutex<BTreeMap<SocketAddr, Option<Vec<Line>>>>>);

    impl Switchboard {
        fn answered(&self, at: SocketAddr) -> Vec<Line> {
            let mut board = self.0.lock().unwrap();
            let waiting = board.get_mut(&at).and_then(Option::as_mut);
            waiting.map(std::mem::take).unwrap_or_default()
        }

        /// Has nobody reach `at` from now on.
        fn cut(&self, at: SocketAddr) {
            self.0.lock().unwrap().insert(at, None);
        }
    }

    struct Dialler {
        from: SocketAddr,
        board: Switchboard,
        dialled: Vec<(SocketAddr, Line)>,
    }

    impl Reach<Line> for Dialler {
        fn dial(&mut self, at: SocketAddr) {
            let mut board = self.board.0.lock().unwrap();
            if let Some(Some(waiting)) = board.get_mut(&at) {
                let (ours, theirs) = pair();
                waiting.push(Box::new(theirs.at(self.from)));
                self.dialled.push((at, Box::new(ours.at(at))));
            }
        }

        fn dialled(&mut self) -> Vec<(SocketAddr, Line)> {
            std::mem::take(&mut self.dialled)
        }
    }

    /// A link that can be cut, losing whatever was on its way.
    struct Cuttable(Local, Arc<AtomicBool>);

    impl Link for Cuttable {
        fn send(&mut self, message: Vec<u8>) -> Result<(), Lost> {
            match self.1.load(Ordering::Relaxed) {
                true => Err(Lost),
                false => self.0.send(message),
            }
        }

        fn receive(&mut self) -> Result<Option<Vec<u8>>, Lost> {
            match self.1.load(Ordering::Relaxed) {
                true => Err(Lost),
                false => self.0.receive(),
            }
        }
    }

    /// A machine in a match between several.
    struct Machine {
        me: u32,
        at: SocketAddr,
        client: Client<Line>,
        world: World,
        host: Option<Host<Line>>,
        succession: Option<Succession<Line>>,
        dialler: Dialler,
        clock: Clock,
        /// Cuts its link to the original host.
        cut: Arc<AtomicBool>,
        /// Whether its copy is still being set up, before the match begins.
        loading: bool,
    }

    impl Machine {
        fn turn(&mut self) {
            for link in self.dialler.board.answered(self.at) {
                match &mut self.host {
                    Some(host) => host.greet(link),
                    None => drop(link),
                }
            }
            if let Some(host) = &mut self.host {
                host.seat();
                match host.waiting() {
                    true => _ = host.wait(),
                    false => _ = host.turn(),
                }
            }
            match self.loading {
                true => _ = self.client.wait(),
                false => _ = self.client.advance(&mut self.world, usize::MAX),
            }
            let lost = self.client.host_lost();
            if lost
                && self
                    .succession
                    .as_ref()
                    .is_none_or(|s| s.leader().is_some())
            {
                let now = self.clock.now();
                let succession = Succession::begin(self.me, &self.client, now);
                let world = (!self.loading).then(|| self.world.clone());
                let charge = self.client.charge(Setup::default(), self.me, world);
                let (ours, theirs) = pair();
                let mut host = Host::take_charge(charge, Box::new(ours) as Line);
                host.clock(self.clock.clone());
                host.multiplayer();
                let received = self.client.received();
                self.client.follow(Box::new(theirs), received);
                self.host = Some(host);
                self.succession = Some(succession);
            }
            if let Some(succession) = &mut self.succession {
                let now = self.clock.now();
                if succession.turn(now, &mut self.client, &mut self.dialler) {
                    self.host = None;
                }
            }
        }
    }

    /// A match hosted by the first of `players`'s machines, each machine
    /// giving one player's orders, with the host's that machine's own.
    struct Match {
        clock: Clock,
        board: Switchboard,
        host: Option<Host<Line>>,
        machines: Vec<Machine>,
    }

    fn address(client: u32) -> SocketAddr {
        ([10, 0, 0, client as u8], 8000).into()
    }

    fn hosted(players: &[u32]) -> Match {
        let mut game = launched(players);
        let host = game.host.as_mut().unwrap();
        host.build(fresh());
        for machine in &mut game.machines {
            machine.client.ready().unwrap();
            machine.loading = false;
        }
        game
    }

    /// As [`hosted`], with every copy yet to be set up and the match yet
    /// to begin.
    fn launched(players: &[u32]) -> Match {
        let clock = Clock::stopped();
        let board = Switchboard::default();
        let mut host: Host<Line> = Host::awaiting(setup(), fresh().sides);
        host.clock(clock.clone());
        host.multiplayer();
        let machines = (players.iter().enumerate())
            .map(|(i, &player)| {
                let me = i as u32 + 1;
                let at = address(me);
                let (ours, theirs) = pair();
                let cut = Arc::new(AtomicBool::new(false));
                let theirs = Cuttable(theirs, cut.clone());
                // The host's own machine has no address to be heard from.
                let ours: Line = match i {
                    0 => Box::new(ours),
                    _ => Box::new(ours.at(at)),
                };
                let client = host.admit(ours, vec![player], &format!("Player {me}"));
                assert_eq!(client, Ok(me));
                let mut theirs: Line = Box::new(theirs);
                crate::welcome(&mut theirs).unwrap().unwrap();
                board.0.lock().unwrap().insert(at, Some(Vec::new()));
                let mut client = Client::new(theirs);
                client.clock(clock.clone());
                Machine {
                    me,
                    at,
                    client,
                    world: fresh(),
                    host: None,
                    succession: None,
                    dialler: Dialler {
                        from: at,
                        board: board.clone(),
                        dialled: Vec::new(),
                    },
                    clock: clock.clone(),
                    cut,
                    loading: true,
                }
            })
            .collect();
        host.trust(1);
        host.want(players.len());
        Match {
            clock,
            board,
            host: Some(host),
            machines,
        }
    }

    impl Match {
        /// Plays `turns` tenths of a second.
        fn play(&mut self, turns: usize) {
            for _ in 0..turns {
                if let Some(host) = &mut self.host {
                    match host.waiting() {
                        true => _ = host.wait(),
                        false => _ = host.turn(),
                    }
                }
                for machine in &mut self.machines {
                    machine.turn();
                }
                self.clock.pass(Duration::from_millis(100));
            }
        }

        /// Has the original host leave, as whoever runs it leaves.
        fn host_leaves(&mut self) {
            self.host.take().unwrap().end();
            self.machines.remove(0);
        }

        /// The machine the old host knew as `client`.
        fn machine(&mut self, client: u32) -> &mut Machine {
            self.machines.iter_mut().find(|m| m.me == client).unwrap()
        }

        /// Whether every machine's copy stands as every other's does.
        fn agree(&self) -> bool {
            let hashes: Vec<_> = (self.machines.iter())
                .map(|m| (m.world.steps, m.world.hash()))
                .collect();
            hashes.windows(2).all(|w| w[0] == w[1])
        }
    }

    fn quit(client: u32, player: u32) -> Gone {
        Gone {
            client,
            players: vec![player],
            name: format!("Player {client}"),
            kicked: false,
        }
    }

    #[test]
    fn the_best_ranked_machine_left_takes_over_as_host_from_one_that_leaves() {
        let mut game = hosted(&[1, 2, 3]);
        game.play(5);
        game.machine(3).client.ask(go(3, 0, [20.0, 20.0])).unwrap();
        // Everyone knows where everyone else is from the start.
        let machines = game.machine(3).client.machines().to_vec();
        let at: Vec<_> = machines.iter().map(|m| (m.client, m.at)).collect();
        assert_eq!(at, [(2, address(2)), (3, address(3))]);
        game.play(5);
        game.host_leaves();
        game.play(20);
        assert!(game.machine(2).host.as_ref().is_some_and(|h| !h.backup()));
        assert!(game.machine(3).host.is_none());
        assert_eq!(
            game.machine(3).succession.as_ref().unwrap().leader(),
            Some(2)
        );
        for client in [2, 3] {
            let machine = game.machine(client);
            assert_eq!(machine.client.take_succeeded(), [2]);
            assert_eq!(machine.client.take_left(), [quit(1, 1)]);
        }
        // The old host's side is a computer's, and the match goes on as
        // one for everyone.
        let steps = game.machine(2).world.steps;
        game.machine(3).client.ask(go(3, 0, [30.0, 30.0])).unwrap();
        game.play(10);
        let world = &game.machine(3).world;
        assert!(world.steps > steps);
        assert!(world.sides.computers.contains_key(&1));
        assert!(game.agree());
        let status = game.machine(3).client.status().unwrap().clone();
        let seats: Vec<_> = status.seats.iter().map(|s| (s.client, s.host)).collect();
        assert_eq!(seats, [(2, true), (3, false)]);
        assert!(!status.held);
    }

    #[test]
    fn one_taking_over_before_the_match_begins_waits_for_every_copy_to_be_set_up() {
        let mut game = launched(&[1, 2, 3]);
        game.play(5);
        game.machine(3).client.ready().unwrap();
        game.play(5);
        game.host_leaves();
        game.play(20);
        assert_eq!(game.machine(3).client.take_succeeded(), [2]);
        // Its own copy isn't set up yet, so nothing begins.
        assert!(game.machine(2).host.as_ref().unwrap().waiting());
        assert_eq!(game.machine(3).world.steps, 0);
        let machine = game.machine(2);
        machine.host.as_mut().unwrap().build(fresh());
        machine.client.ready().unwrap();
        machine.loading = false;
        game.machine(3).loading = false;
        game.play(10);
        // The other's copy was set up before the host went, and the new
        // host heard so as it followed.
        assert!(game.machine(3).world.steps > 0);
        assert!(game.machine(3).world.sides.computers.contains_key(&1));
        assert!(game.agree());
    }

    #[test]
    fn one_taking_over_that_missed_the_match_beginning_does_not_begin_it_again() {
        let mut game = launched(&[1, 2, 3]);
        game.host.as_mut().unwrap().build(fresh());
        for machine in &mut game.machines {
            machine.client.ready().unwrap();
        }
        game.play(2);
        for machine in &mut game.machines {
            machine.loading = false;
        }
        // The best-ranked machine left hears nothing more from the host,
        // which begins the match without it hearing.
        game.machine(2).cut.store(true, Ordering::Relaxed);
        let host = game.host.as_mut().unwrap();
        for _ in 0..3 {
            host.turn();
            for machine in &mut game.machines[2..] {
                let _ = machine.client.advance(&mut machine.world, usize::MAX);
            }
        }
        assert_eq!(game.machine(2).world.steps, 0);
        assert!(game.machine(3).world.steps > 0);
        game.host_leaves();
        game.play(20);
        assert_eq!(game.machine(3).client.take_succeeded(), [2]);
        game.play(10);
        assert!(game.agree());
    }

    #[test]
    fn a_new_host_first_collects_the_bundles_it_missed() {
        let mut game = hosted(&[1, 2, 3]);
        game.play(5);
        // The best-ranked machine left loses its link to the host first,
        // and the host goes on a while without it.
        game.machine(2).cut.store(true, Ordering::Relaxed);
        let host = game.host.as_mut().unwrap();
        for _ in 0..3 {
            host.turn();
            for machine in &mut game.machines[2..] {
                let _ = machine.client.advance(&mut machine.world, usize::MAX);
            }
        }
        let ahead = game.machine(3).world.steps;
        assert!(game.machine(2).world.steps < ahead);
        game.host_leaves();
        game.play(20);
        // Neither had to undo anything, and they go on together.
        assert!(game.machine(2).world.steps > ahead);
        assert!(game.agree());
        assert_eq!(game.machine(3).client.take_succeeded(), [2]);
    }

    #[test]
    fn a_host_that_is_lost_holds_the_match_until_it_is_dropped() {
        let mut game = hosted(&[1, 2, 3]);
        game.play(5);
        // Lost, rather than leaving: it says nothing.
        drop(game.host.take());
        game.machines.remove(0);
        game.play(5);
        let status = game.machine(3).client.status().unwrap().clone();
        assert!(status.held);
        let old = status.seats.iter().find(|s| s.client == 1).unwrap();
        assert_eq!(old.standing, Standing::Disconnected);
        assert!(game.machine(2).host.as_ref().unwrap().backup());
        let steps = game.machine(2).world.steps;
        for client in [2, 3] {
            game.machine(client).client.vote(true).unwrap();
        }
        // Its allowance runs out after the fifteen seconds every player
        // starts with again, and it's dropped.
        game.play(140);
        assert_eq!(game.machine(3).world.steps, steps);
        game.play(20);
        assert!(game.machine(3).world.steps > steps);
        assert_eq!(game.machine(3).client.take_succeeded(), [2]);
        assert_eq!(game.machine(3).client.take_left(), [quit(1, 1)]);
        assert!(!game.machine(2).host.as_ref().unwrap().backup());
        assert!(game.agree());
    }

    #[test]
    fn one_that_takes_over_lets_nobody_new_in() {
        let mut game = hosted(&[1, 2]);
        game.play(5);
        game.host_leaves();
        game.play(10);
        let (ours, mut theirs) = pair();
        let host = game.machine(2).host.as_mut().unwrap();
        host.greet(Box::new(ours));
        crate::join(&mut theirs, vec![], "Bob".into(), Default::default()).unwrap();
        assert_eq!(host.seat(), [Err(Refusal::NotOriginal)]);
    }

    #[test]
    fn a_machine_that_reaches_nobody_takes_over_alone() {
        let mut game = hosted(&[1, 2, 3]);
        game.play(5);
        game.board.cut(address(2));
        game.host_leaves();
        game.play(10);
        // Each is in charge of its own hold, with the other lost to it.
        for client in [2, 3] {
            let machine = game.machine(client);
            assert!(machine.host.as_ref().is_some_and(|h| h.backup()));
            assert!(machine.client.status().unwrap().held);
        }
    }
}
