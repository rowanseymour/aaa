//! Going back to a LAN game's lobby once its host ends the match
//! ([multiplayer#back-to-lobby]): everyone still in it leaves for the
//! debriefing with the game already back in its lobby, whose Exit shows
//! it them. A match that fails to load, once every machine has said how
//! loading went, goes straight back to the lobby from the loading screen
//! ([multiplayer#load-failure]).
//!
//! [multiplayer#back-to-lobby]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
//! [multiplayer#load-failure]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml

use bevy::prelude::*;
use tghost::{Entry, Lobby};

use crate::lan::{Hosting, Staged};
use crate::orders::{Closed, Line, Orders};
use crate::{Screen, ticking::Telling};

pub struct ReturningPlugin;

impl Plugin for ReturningPlugin {
    fn build(&self, app: &mut App) {
        let loading_or_match = in_state(Screen::Loading).or_else(in_state(Screen::Match));
        app.add_systems(
            Update,
            (fail_back, follow_end)
                .chain()
                .after(Telling)
                .run_if(loading_or_match)
                .run_if(resource_exists::<Orders>),
        )
        .add_systems(Update, come_back.run_if(resource_exists::<Returning>))
        .add_systems(
            Update,
            give_up
                .after(Telling)
                .run_if(in_state(Screen::Loading))
                .run_if(resource_exists::<Orders>)
                .run_if(not(resource_exists::<crate::loading::Preparing>)),
        );
    }
}

/// The link to the host of a game whose match it ended, until the host
/// lets the game back into its lobby, and where the host is.
#[derive(Resource)]
pub(crate) struct Returning {
    link: Option<Line>,
    at: Option<String>,
    /// Whether the match ended before it began, which goes straight to
    /// the lobby rather than through the debriefing.
    straight: bool,
}

/// Takes the match hosted here back to its lobby once it can't begin, as
/// a copy of it couldn't be set up.
fn fail_back(mut commands: Commands, mut orders: ResMut<Orders>) {
    if !orders.failed() {
        return;
    }
    info!("a copy of the match couldn't be set up, so it goes back to its lobby");
    close(&mut commands, &mut orders, true);
}

/// Leaves a match whose host elsewhere has ended it, for the debriefing
/// or, before it began, the lobby, keeping the link to the host for the
/// lobby that comes on it.
fn follow_end(mut commands: Commands, mut orders: ResMut<Orders>) {
    if !orders.ended() {
        return;
    }
    let straight = orders.waiting();
    let (link, at, reach) = orders.hand_back();
    // As on joining, so the lobby can be held should its host be lost.
    if let Some(reach) = reach {
        commands.insert_resource(reach);
    }
    commands.insert_resource(Returning {
        link: Some(link),
        at,
        straight,
    });
    if !straight {
        commands.run_system_cached(crate::leaving::leave_match);
    }
}

/// Leaves the loading screen of a match that failed to load here for the
/// LAN screen if its host goes before sending everyone back: only a match
/// under way has anything to stay for.
fn give_up(
    mut commands: Commands,
    orders: Res<Orders>,
    words: Res<crate::lan::Words>,
    screens: Query<Entity, With<crate::loading::LoadingScreen>>,
    mut next: ResMut<NextState<Screen>>,
) {
    if !orders.gone() {
        return;
    }
    screens.iter().for_each(|e| commands.entity(e).despawn());
    commands.insert_resource(crate::lan::Notice(words.failed.clone()));
    next.set(Screen::Lan);
}

/// Lets the game back into its lobby once the host has, or lets it go if
/// the host is lost first. One whose match never began goes to its lobby
/// screen then, or to the LAN screen.
fn come_back(
    mut commands: Commands,
    mut returning: ResMut<Returning>,
    mut next: ResMut<NextState<Screen>>,
) {
    let Some(link) = returning.link.take() else {
        return;
    };
    let straight = returning.straight;
    match Entry::entered(link) {
        Ok(Ok(entry)) => {
            let at = returning.at.take();
            commands.insert_resource(Staged { entry, at });
            commands.remove_resource::<Returning>();
            if straight {
                next.set(Screen::Lobby);
            }
        }
        Ok(Err(link)) => returning.link = Some(link),
        Err(e) => {
            warn!("the game's host was lost before it was back in its lobby: {e:?}");
            commands.remove_resource::<Returning>();
            if straight {
                next.set(Screen::Lan);
            }
        }
    }
}

/// The game as it was launched, from the lobby this machine was in, for
/// it to take everyone back to should it end up hosting the match
/// ([multiplayer#lobby-return-after-handover]).
///
/// [multiplayer#lobby-return-after-handover]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml
#[derive(Resource)]
pub(crate) struct LaunchedFrom {
    pub(crate) staging: tghost::Staging,
    /// The person at this machine.
    pub(crate) me: u32,
}

/// Ends the match hosted here for everyone in it, taking the game back to
/// the lobby it was launched from with those still in it, if it was
/// launched from one, and if `straight` there or else to the LAN screen.
pub(crate) fn close(commands: &mut Commands, orders: &mut Orders, straight: bool) {
    let closed = orders.close();
    commands.queue(move |world: &mut World| {
        let back = closed.is_some_and(|closed| reopen(world, closed));
        if straight {
            let screen = if back { Screen::Lobby } else { Screen::Lan };
            world.resource_mut::<NextState<Screen>>().set(screen);
        }
    });
}

/// Takes the game back to the lobby it launched the match from, as the
/// match's host, with those still in it. Whether it's back in a lobby.
fn reopen(world: &mut World, closed: Closed) -> bool {
    let Closed { back, own, reach } = closed;
    let launched = (world.get_resource_mut::<Hosting>()).and_then(|mut h| h.launched.take());
    let taken = match launched {
        Some(mut lobby) => {
            lobby.reopen(back);
            let mut hosting = world.resource_mut::<Hosting>();
            hosting.lobby = Some(lobby);
            hosting.launch = false;
            None
        }
        // One that took over from the host that launched it.
        None => {
            let Some(from) = world.get_resource::<LaunchedFrom>() else {
                return false;
            };
            let Some(reach) = reach else {
                return false;
            };
            let lobby = Lobby::reopen_after_handover(from.staging.clone(), from.me, back);
            Some((lobby, reach))
        }
    };
    let Ok(Ok(entry)) = Entry::entered(own) else {
        warn!("the game wasn't let back into the lobby it hosts");
        return false;
    };
    if let Some((lobby, reach)) = taken {
        crate::handover::run_taken(world, lobby, &entry, reach);
    }
    world.insert_resource(Staged { entry, at: None });
    true
}
