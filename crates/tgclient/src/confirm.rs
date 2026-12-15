//! A question asked over everything else and answered Ok or Cancel, as the
//! game asks before doing what can't be undone, such as quitting.

use bevy::ecs::observer::IntoEntityObserver;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use crate::Screen;
use crate::ui::{self, Font, layer};

/// What the dialog's buttons say, and the game's question.
#[derive(Resource, Clone)]
pub struct Words {
    pub ok: String,
    cancel: String,
    /// The game's question before what can't be undone.
    pub sure: String,
}

impl Words {
    pub fn of(strings: &tgdata::Strings) -> Self {
        let said = crate::ui::said(strings);
        Words {
            ok: said("button_ok", "Ok"),
            cancel: said("button_cancel", "Cancel"),
            sure: said("important_command_confirm", "Are you sure?"),
        }
    }
}

impl Words {
    pub fn cancel(&self) -> String {
        self.cancel.clone()
    }
}

words_default!(Words);

/// The scrim a question is asked on, which goes when it's answered.
#[derive(Component)]
pub(crate) struct Question;

/// What a [`Question`] asks, for an interface that draws it its own way:
/// its words, the box our interface draws it in, what else is put in that
/// box, and the row its answers go in.
#[derive(Component)]
pub(crate) struct Asking {
    pub words: String,
    pub panel: Entity,
    pub body: Entity,
    pub row: Entity,
}

/// An answer to a [`Question`]: its words and what it's
/// [`called`](ui::called).
#[derive(Component)]
pub(crate) struct Answer {
    pub words: String,
    pub id: String,
}

pub struct ConfirmPlugin;

impl Plugin for ConfirmPlugin {
    fn build(&self, app: &mut App) {
        // Ahead of everything else that reads Escape, so the press that
        // cancels a question doesn't also close what it was asked over; but
        // not under the console, whose Escape it is.
        app.init_resource::<Confirming>().add_systems(
            PreUpdate,
            cancel.after(InputSystems).run_if(crate::console::closed),
        );
    }
}

/// Whether the commands that can't be undone ask first, as the options
/// have it.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Confirming(pub bool);

impl Default for Confirming {
    fn default() -> Self {
        Confirming(true)
    }
}

/// Asks `question` on `screen`, running `ok` if it's answered Ok; either
/// answer, Escape, or leaving the screen takes the question down.
pub fn confirm<M>(
    commands: &mut Commands,
    words: &Words,
    screen: Screen,
    question: impl Into<String>,
    ok: impl IntoEntityObserver<M>,
) {
    let asked = ask(commands, screen, question);
    offer(commands, asked, words.ok.clone(), "confirm.ok", ok);
    let cancel = offer(
        commands,
        asked,
        words.cancel.clone(),
        "confirm.cancel",
        nothing,
    );
    // Escape answers Cancel, so it's the one marked as the default.
    commands.entity(cancel).insert(ui::Chosen(true));
}

/// What an answer that only takes its question down does.
pub fn nothing(_: On<Activate>) {}

/// A question put up, and the row its answers go in.
#[derive(Clone, Copy)]
pub struct Asked {
    root: Entity,
    row: Entity,
    dialog: Entity,
}

impl Asked {
    /// The box the question is in, to put more in under it.
    pub fn dialog(&self) -> Entity {
        self.dialog
    }

    /// What takes the question down when despawned.
    pub fn root(&self) -> Entity {
        self.root
    }
}

/// Puts `question` up on `screen` with no answers yet: [`offer`] adds
/// them. Escape or leaving the screen takes it down.
pub fn ask(commands: &mut Commands, screen: Screen, question: impl Into<String>) -> Asked {
    let question = question.into();
    let root = commands
        .spawn((Question, DespawnOnExit(screen), ui::scrim(layer::QUESTION)))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            ui::panel(
                ui::Surface::Panel,
                Node {
                    width: px(480),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    padding: UiRect::all(px(32)),
                    row_gap: px(32),
                    border: UiRect::all(px(1)),
                    ..default()
                },
            ),
            ui::Edge::Card,
        ))
        .id();
    commands.spawn((ui::text(question.clone(), Font::Question), ChildOf(dialog)));
    // What's put in the box goes between the question and the answers.
    let body = commands
        .spawn((
            ChildOf(dialog),
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            },
        ))
        .id();
    let row = commands
        .spawn((
            ChildOf(dialog),
            Node {
                width: percent(100),
                column_gap: px(32),
                ..default()
            },
        ))
        .id();
    commands.entity(root).insert(Asking {
        words: question,
        panel: dialog,
        body,
        row,
    });
    Asked {
        root,
        row,
        dialog: body,
    }
}

/// Adds an answer saying `words` to a question, called `id` for the
/// console: giving it runs `then`, and takes the question down.
pub fn offer<M>(
    commands: &mut Commands,
    asked: Asked,
    words: String,
    id: &str,
    then: impl IntoEntityObserver<M>,
) -> Entity {
    let Asked { root, row, .. } = asked;
    // Already gone if Escape or another answer took it down this frame.
    let dismiss = move |_: On<Activate>, mut commands: Commands| {
        commands.entity(root).try_despawn();
    };
    let said = Answer {
        words: words.clone(),
        id: id.to_string(),
    };
    commands
        .spawn((answer(words), ui::called(id), said, ChildOf(row)))
        .observe(then)
        .observe(dismiss)
        .id()
}

/// A [`ui::button`] sharing its row equally with the other answers.
fn answer(words: String) -> impl Bundle {
    let node = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        ..ui::padded()
    };
    ui::shaped_button(words, Font::Large, node)
}

/// Takes the questions down on Escape, as Cancel would.
fn cancel(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    questions: Query<Entity, With<Question>>,
    mut commands: Commands,
) {
    if questions.is_empty() || !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    keys.clear_just_pressed(KeyCode::Escape);
    take_down(&mut commands, &questions);
}

/// Takes down every question that's up.
pub fn take_down(commands: &mut Commands, questions: &Query<Entity, With<Question>>) {
    questions
        .iter()
        .for_each(|q| commands.entity(q).try_despawn());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Answered(bool);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, ConfirmPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::console::Console>()
            .init_resource::<Answered>();
        app.update();
        let world = app.world_mut();
        let words = Words::default();
        let mut commands = world.commands();
        confirm(
            &mut commands,
            &words,
            Screen::MainMenu,
            "Sure?",
            |_: On<Activate>, mut a: ResMut<Answered>| {
                a.0 = true;
            },
        );
        world.flush();
        app
    }

    fn press(app: &mut App, words: &str) {
        let world = app.world_mut();
        let mut labels = world.query::<(&Text, &ChildOf)>();
        let found = labels.iter(world).find(|(text, _)| text.0 == words);
        let entity = found.expect("no such button").1.parent();
        world.trigger(Activate { entity });
        app.update();
    }

    fn asking(app: &mut App) -> bool {
        let world = app.world_mut();
        world.query::<&Question>().iter(world).count() > 0
    }

    fn answered(app: &App) -> bool {
        app.world().resource::<Answered>().0
    }

    #[test]
    fn ok_does_it_and_takes_the_question_down() {
        let mut app = app();
        assert!(asking(&mut app));
        press(&mut app, "Ok");
        assert!(answered(&app) && !asking(&mut app));
    }

    #[test]
    fn cancel_takes_the_question_down_without_doing_it() {
        let mut app = app();
        press(&mut app, "Cancel");
        assert!(!answered(&app) && !asking(&mut app));
    }

    #[test]
    fn escape_cancels_and_is_used_up() {
        let mut app = app();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::Escape);
        app.update();
        assert!(!answered(&app) && !asking(&mut app));
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::Escape));
    }
}
