//! Carrying on when the host goes: a machine that joined a game listens
//! where it's heard from, so that the others can reach it should it take
//! over as host, and reaches them from there should another.

use std::net::SocketAddr;
use std::time::Instant;

use bevy::prelude::*;
use tghost::{Lobby, Reach, Refusal, Succession};
use tgnet::quic::{Dialling, Listener};

use crate::Data;
use crate::lan::Staged;
use crate::orders::Line;

/// Where a machine that joined a game listens, which is where the host
/// hears it from, and the connections it's making to the others.
#[derive(Resource)]
pub(crate) struct Reachable {
    listener: Listener,
    dialling: Vec<Dialling>,
}

impl Reachable {
    /// Listens on any port this machine has free.
    pub(crate) fn listen() -> Result<Reachable, String> {
        let listener = tgnet::quic::listen(([0, 0, 0, 0], 0).into())?;
        Ok(Reachable {
            listener,
            dialling: Vec::new(),
        })
    }

    /// Starts connecting to the host at `at`, from where it listens.
    pub(crate) fn dial_host(&self, at: SocketAddr) -> Dialling {
        self.listener.dial(at)
    }

    /// A link from the next machine to have connected, if one has.
    pub(crate) fn accept(&mut self) -> Option<Line> {
        self.listener.accept().map(|l| Box::new(l) as Line)
    }
}

impl Reach<Line> for Reachable {
    fn dial(&mut self, at: SocketAddr) {
        self.dialling.push(self.listener.dial(at));
    }

    fn dialled(&mut self) -> Vec<(SocketAddr, Line)> {
        let mut dialled = Vec::new();
        self.dialling.retain_mut(|d| match d.dialled() {
            None => true,
            Some(Ok(link)) => {
                dialled.push((d.to(), Box::new(link) as Line));
                false
            }
            Some(Err(e)) => {
                debug!("couldn't reach {}: {e}", d.to());
                false
            }
        });
        dialled
    }
}

/// Settling who takes over a game being set up whose host has gone, and
/// the game this machine has taken charge of meanwhile, if it has.
#[derive(Resource)]
pub(crate) struct LobbyHandover {
    succession: Succession<Line>,
    lobby: Option<Lobby<Line>>,
}

/// Has this machine take charge of the game being set up that it joined,
/// once its host has gone, and begin settling who takes over. Whether it
/// can: only a machine that joined from elsewhere listens for the others.
pub(crate) fn take_charge(
    commands: &mut Commands,
    staged: &mut Staged,
    reachable: Option<&Reachable>,
    (data, user): (&Data, Option<&std::path::Path>),
) -> bool {
    if staged.at.is_none() || reachable.is_none() {
        return false;
    }
    let me = staged.entry.me();
    let succession = Succession::begin(me, &staged.entry, Instant::now());
    let staging = staged.entry.staging().clone();
    let (ours, theirs) = tghost::pair();
    let mut lobby = Lobby::take_charge(staging, String::new(), me, Box::new(ours) as Line);
    lobby.name_by(tghost::Naming::of(&data.0.strings(), &Default::default()));
    lobby.installed(data.0.install());
    lobby.files_from(crate::staging::files(data, user.map(Into::into)));
    staged.entry.follow(Box::new(theirs));
    staged.at = None;
    info!("the game's host has gone, and this machine has taken charge");
    commands.insert_resource(LobbyHandover {
        succession,
        lobby: Some(lobby),
    });
    true
}

/// Runs the game this machine took charge of while it does, letting in
/// those that follow it and launching it once it's counted down, and
/// settles who takes over: once a better one takes it on, it follows that
/// one.
pub(crate) fn hand_lobby_over(
    mut commands: Commands,
    mut handover: ResMut<LobbyHandover>,
    mut reachable: ResMut<Reachable>,
    staged: Option<ResMut<Staged>>,
    chosen: Res<crate::lobby::Lobby>,
    mut launches: ResMut<crate::last_launch::Launches>,
) {
    let Some(mut staged) = staged else {
        return;
    };
    let handover = &mut *handover;
    while let Some(mut link) = reachable.accept() {
        match handover.lobby.as_mut() {
            Some(lobby) => lobby.greet(link),
            None => tghost::refuse(&mut link, Refusal::NotOriginal),
        }
    }
    if let Some(lobby) = handover.lobby.as_mut() {
        lobby.seat();
        if lobby.turn() {
            match chosen.setup(tghost::fresh_seed()) {
                Some((setup, _, _)) => {
                    launches.launched(&chosen, true);
                    let lobby = handover.lobby.take().expect("a lobby to launch");
                    let host = lobby.launch(setup, chosen.sides());
                    commands.insert_resource(crate::staging::Launched(Box::new(host)));
                    // Nobody's to take over from it now.
                    commands.remove_resource::<LobbyHandover>();
                    return;
                }
                // Nothing to play: it doesn't launch after all.
                None => lobby.stop(),
            }
        }
    }
    let reach: &mut Reachable = &mut reachable;
    if handover
        .succession
        .turn(Instant::now(), &mut staged.entry, reach)
    {
        handover.lobby = None;
        staged.at = handover.succession.leader_at().map(|at| at.to_string());
        info!("following {:?} as host", staged.at);
    }
}

/// Lets go of everything to do with a game this machine joined.
pub(crate) fn forget(commands: &mut Commands) {
    commands.remove_resource::<LobbyHandover>();
    commands.remove_resource::<Reachable>();
}
