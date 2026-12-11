//! Going back to a LAN game's lobby once its host ends the match
//! ([multiplayer#back-to-lobby]): everyone still in it leaves for the
//! debriefing with the game already back in its lobby, whose Exit shows
//! it them.
//!
//! [multiplayer#back-to-lobby]: https://github.com/rowanseymour/aaa/blob/main/docs/spec/multiplayer.toml

use bevy::prelude::*;
use tghost::Entry;

use crate::lan::{Hosting, Staged};
use crate::orders::{Line, Orders};
use crate::{Screen, ticking::Telling};

pub struct ReturningPlugin;

impl Plugin for ReturningPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            follow_end
                .after(Telling)
                .run_if(in_state(Screen::Match))
                .run_if(resource_exists::<Orders>),
        )
        .add_systems(Update, come_back.run_if(resource_exists::<Returning>));
    }
}

/// The link to the host of a game whose match it ended, until the host
/// lets the game back into its lobby, and where the host is.
#[derive(Resource)]
pub(crate) struct Returning {
    link: Option<Line>,
    at: Option<String>,
}

/// Leaves a match whose host elsewhere has ended it for the debriefing,
/// keeping the link to the host for the lobby that comes on it.
fn follow_end(mut commands: Commands, mut orders: ResMut<Orders>) {
    if !orders.ended() {
        return;
    }
    let (link, at, reach) = orders.hand_back();
    // As on joining, so the lobby can be held should its host be lost.
    if let Some(reach) = reach {
        commands.insert_resource(reach);
    }
    commands.insert_resource(Returning {
        link: Some(link),
        at,
    });
    commands.run_system_cached(crate::leaving::leave_match);
}

/// Lets the game back into its lobby once the host has, or lets it go if
/// the host is lost first.
fn come_back(mut commands: Commands, mut returning: ResMut<Returning>) {
    let Some(link) = returning.link.take() else {
        return;
    };
    match Entry::entered(link) {
        Ok(Ok(entry)) => {
            let at = returning.at.take();
            commands.insert_resource(Staged { entry, at });
            commands.remove_resource::<Returning>();
        }
        Ok(Err(link)) => returning.link = Some(link),
        Err(e) => {
            warn!("the game's host was lost before it was back in its lobby: {e:?}");
            commands.remove_resource::<Returning>();
        }
    }
}

/// Ends the match hosted here for everyone in it, taking the game back to
/// the lobby it was launched from, if it was launched here, with those
/// still in it.
pub(crate) fn close(commands: &mut Commands, orders: &mut Orders, hosting: Option<&mut Hosting>) {
    let Some((back, own)) = orders.close() else {
        return;
    };
    // One that took over from the host that launched it has no lobby to
    // go back to, and lets everyone go.
    let Some(hosting) = hosting.filter(|h| h.launched.is_some()) else {
        return;
    };
    let mut lobby = hosting.launched.take().expect("a lobby to go back to");
    lobby.reopen(back);
    hosting.lobby = Some(lobby);
    hosting.launch = false;
    match Entry::entered(own) {
        Ok(Ok(entry)) => commands.insert_resource(Staged { entry, at: None }),
        _ => warn!("the game wasn't let back into the lobby it hosts"),
    }
}
