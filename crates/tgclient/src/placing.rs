//! Placing a building the selection's to put up, chosen from its Build
//! menu: a click on the map orders it there, and pressing and dragging
//! before letting go turns it along the drag.

use bevy::prelude::*;

use crate::actions::{self, Page};
use crate::pointing::{Pointer, Pointing};
use crate::{Loaded, Local, Orders, Selection, Sim};

/// Where the building being placed was pressed down on, while the press
/// lasts.
#[derive(Resource, Default)]
pub struct Anchor(pub Option<[f32; 2]>);

/// What's being placed: its template, where and facing which way, and
/// whether it would go up there; `None` while nothing is, or the cursor's
/// off the map.
pub(crate) fn placed(
    page: Page,
    sim: &tgsim::World,
    selected: &[usize],
    player: Option<u32>,
    anchor: Option<[f32; 2]>,
    cursor: Option<[f32; 2]>,
) -> Option<(tgdata::Id, [f32; 2], [f32; 2], bool)> {
    let Page::Placing(i) = page else {
        return None;
    };
    let template = actions::builds(sim, selected).get(i)?.clone();
    let building = sim.rules().buildable.get(&template);
    let snap = |at| building.map_or(at, |b| sim.place_preview(b, at));
    // Turned by where the mouse is, so a wobble across a tile line doesn't
    // count as a drag.
    let (at, facing) = match (anchor, cursor) {
        (Some(at), Some(to)) => (snap(at), turned(snap(at), to)),
        (Some(at), None) => (snap(at), actions::UNPACK_FACING),
        (None, Some(at)) => (snap(at), actions::UNPACK_FACING),
        (None, None) => return None,
    };
    let facing = sim.build_facing(&template, facing);
    let fits = player.is_some_and(|p| sim.room_to_build(p, &template, at, facing));
    Some((template, at, facing, fits))
}

/// The way a building pressed down on at `at` faces, dragged to `to`: along
/// the drag, or the default way without one.
fn turned(at: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    crate::facing::dragged(at, to).unwrap_or(actions::UNPACK_FACING)
}

/// Orders the building being placed where the press let go, if it would
/// go up there; a right click calls placing off.
#[allow(clippy::too_many_arguments)]
pub fn place(
    (buttons, keys): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>),
    pointer: Pointer,
    loaded: Res<Loaded>,
    local: Res<Local>,
    selection: Res<Selection>,
    sim: Res<Sim>,
    mut orders: ResMut<Orders>,
    mut page: ResMut<Page>,
    mut anchor: ResMut<Anchor>,
    time: Res<Time>,
    mut sounds: ResMut<crate::sound::Sounds>,
) {
    if !matches!(*page, Page::Placing(_)) {
        anchor.0 = None;
        return;
    }
    if buttons.just_pressed(MouseButton::Right) {
        *page = Page::Orders;
        anchor.0 = None;
        return;
    }
    // A press let go over the interface, which this doesn't hear, is dropped.
    if !buttons.pressed(MouseButton::Left) && !buttons.just_released(MouseButton::Left) {
        anchor.0 = None;
    }
    let cursor = pointer.at(&loaded.map.ground).and_then(Pointing::ground);
    if buttons.just_pressed(MouseButton::Left) {
        anchor.0 = cursor;
        return;
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let (Some(player), Some(at)) = (local.0, anchor.0.take()) else {
        return;
    };
    let Some((template, at, facing, true)) = placed(
        *page,
        &sim.0,
        selection.organizations(),
        Some(player),
        Some(at),
        cursor,
    ) else {
        return;
    };
    let size = loaded.map.ground.size();
    orders.queue(crate::commanding::queuing(&keys));
    let mut sent = Vec::new();
    for build in build_orders(
        &sim.0,
        selection.organizations(),
        &template,
        (at, facing),
        size,
    ) {
        let tgsim::Command::Build { organization, .. } = build else {
            continue;
        };
        match orders.give(&sim.0, player, build) {
            Ok(()) => sent.push(organization),
            Err(e) => debug!("can't build: {e:?}"),
        }
    }
    crate::commanding::acknowledge(
        &sim.0,
        Some(&loaded.map.ground),
        &mut sounds,
        &time,
        player,
        &sent,
    );
    *page = Page::Orders;
}

/// The Build orders placing `template` at `at` facing `facing` gives the
/// selection on a map `size` across: one for each that can build it, at
/// the place plus its offset from the selection's centre, as for a move.
/// The rest ignore it, though they count towards the centre.
fn build_orders(
    sim: &tgsim::World,
    selected: &[usize],
    template: &tgdata::Id,
    (at, facing): ([f32; 2], [f32; 2]),
    size: f32,
) -> Vec<tgsim::Command> {
    let spots = crate::commanding::spread(sim, selected, at, size);
    (selected.iter().copied().zip(spots))
        .filter(|&(r, _)| sim.organizations[r].unpacks.is_none())
        .filter(|&(r, _)| sim.buildable(r).contains(template))
        .map(|(organization, at)| tgsim::Command::Build {
            organization,
            template: template.clone(),
            at,
            facing,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_builder_selected_builds_at_its_place_from_the_selections_centre() {
        let mut sim = crate::orders::testing::fresh();
        // The first squad, at 10,10, builds; the second, at 10,20, doesn't.
        let fighter = tgdata::Fighter {
            builds: vec![tgdata::Id::from("bunker")],
            ..Default::default()
        };
        sim.units[0].fighter = Some(fighter);
        let bunker = tgdata::Id::from("bunker");
        let orders = build_orders(&sim, &[0, 1], &bunker, ([30.0, 30.0], [0.0, -1.0]), 100.0);
        assert_eq!(
            orders,
            [tgsim::Command::Build {
                organization: 0,
                template: bunker.clone(),
                at: [30.0, 25.0],
                facing: [0.0, -1.0],
            }]
        );
        assert!(build_orders(&sim, &[1], &bunker, ([30.0, 30.0], [0.0, -1.0]), 100.0).is_empty());
    }

    #[test]
    fn a_drag_turns_the_building_along_it_and_a_short_one_doesnt() {
        assert_eq!(turned([5.0, 5.0], [5.0, 9.0]), [0.0, 1.0]);
        assert_eq!(turned([5.0, 5.0], [2.0, 5.0]), [-1.0, 0.0]);
        assert_eq!(turned([5.0, 5.0], [5.5, 5.0]), actions::UNPACK_FACING);
    }
}
