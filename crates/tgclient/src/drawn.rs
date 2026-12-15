//! What both interfaces describe the same way and either may draw, such
//! as a question or the game menu. The description is kept on an entity
//! of its own, and whichever interface is up draws a [`Picture`] of it
//! under that entity, whose buttons press the description's own; when the
//! interface changes, the picture goes for the next one to draw.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

/// Something described, once an interface has drawn it.
#[derive(Component)]
pub(crate) struct Drawn;

/// What an interface drew something [`Drawn`] with, under it.
#[derive(Component)]
pub(crate) struct Picture;

/// What a drawn button does when pressed: presses `target`, the part of
/// the description it stands for.
pub(crate) fn presses(target: Entity) -> impl Fn(On<Activate>, Commands) {
    move |_, mut commands| {
        commands.trigger(Activate { entity: target });
    }
}

/// What's described as `T` and drawn.
type DrawnAs<T> = (With<T>, With<Drawn>);

/// Takes down the pictures of everything described as `T`, for the
/// interface up next to draw.
pub(crate) fn redraw<T: Component>(
    mut commands: Commands,
    described: Query<(Entity, Option<&Children>), DrawnAs<T>>,
    pictures: Query<(), With<Picture>>,
) {
    for (root, children) in &described {
        commands.entity(root).try_remove::<Drawn>();
        for &child in children.into_iter().flatten() {
            if pictures.contains(child) {
                commands.entity(child).try_despawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Component)]
    struct Described;

    #[test]
    fn redrawing_takes_down_only_the_picture() {
        let mut app = App::new();
        app.add_systems(Update, redraw::<Described>);
        let world = app.world_mut();
        let root = world.spawn((Described, Drawn)).id();
        let picture = world.spawn((Picture, ChildOf(root))).id();
        let other = world.spawn(ChildOf(root)).id();
        app.update();
        let world = app.world();
        assert!(world.get::<Drawn>(root).is_none());
        assert!(world.get_entity(picture).is_err());
        assert!(world.get_entity(other).is_ok());
    }
}
