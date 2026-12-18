//! Verbs for the window and the interface around a match: screenshots,
//! pressing buttons and keys, waiting, and the clock, scale and tint.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::Real;
use bevy::window::PrimaryWindow;
use tgrender::shot::Taken;

use crate::{Orders, Screen};
use tgsim::Action;

use super::play::barred;
use super::verbs::{Reply, number, usage};
use super::{Console, SETTLE_FRAMES};

pub(crate) fn screenshot(world: &mut World, args: &[&str]) -> Reply {
    let [path] = args else {
        return Err(usage("screenshot"));
    };
    let path = std::path::PathBuf::from(path);
    // A windowless run draws to an image, which is saved once it's settled.
    if !tgrender::shot::take(world, path.clone()) {
        world.spawn(Screenshot::primary_window()).observe(
            move |captured: On<ScreenshotCaptured>, mut commands: Commands| {
                let saved = tgrender::shot::save(&captured.image, &path)
                    .map(|_| path.clone())
                    .map_err(|e| format!("{}: {e}", path.display()));
                commands.trigger(Taken(saved));
            },
        );
    }
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let mut console = world.resource_mut::<Console>();
    console.shots += 1;
    console.shot_asked = now;
    Ok(String::new())
}

/// Says how a screenshot went, and lets the next command run.
pub(crate) fn shot_taken(taken: On<Taken>, mut console: ResMut<Console>) {
    let said = match &taken.0 {
        Ok(path) => format!("saved {}", path.display()),
        Err(e) => format!("screenshot: {e}"),
    };
    console.say(&said);
    console.shots = console.shots.saturating_sub(1);
}

pub(crate) fn ui(world: &mut World) -> String {
    let (buttons, unnamed) = crate::drive::buttons(world);
    let whys = crate::actions::whys(world);
    let why = |b: &crate::drive::Seen| {
        let slot = world.get::<crate::actions::Slot>(b.entity)?;
        whys[slot.0].as_deref()
    };
    let line = |b: &crate::drive::Seen| match (b.chosen, why(b)) {
        (_, Some(why)) => format!("{}  # dimmed: {why}", b.id),
        (true, None) => format!("{}  # chosen", b.id),
        (false, None) => b.id.clone(),
    };
    let mut lines: Vec<String> = buttons.iter().map(line).collect();
    if unnamed > 0 {
        lines.push(format!("# and {unnamed} with no id"));
    }
    lines.join("\n")
}

pub(crate) fn drag(world: &mut World, args: &[&str]) -> Reply {
    let [from, to] = args else {
        return Err(usage("drag"));
    };
    crate::drive::drag(world, from, to)?;
    world.resource_mut::<Console>().settling = SETTLE_FRAMES;
    Ok(String::new())
}

pub(crate) fn slide(world: &mut World, args: &[&str]) -> Reply {
    let [id, share] = args else {
        return Err(usage("slide"));
    };
    let share: f32 = share.parse().map_err(|_| usage("slide"))?;
    if !(0.0..=1.0).contains(&share) {
        return Err(usage("slide"));
    }
    crate::drive::slide(world, id, share)?;
    world.resource_mut::<Console>().settling = SETTLE_FRAMES;
    Ok(String::new())
}

pub(crate) fn hover(world: &mut World, args: &[&str]) -> Reply {
    let id = match args {
        [] => None,
        [id] => Some(*id),
        _ => return Err(usage("hover")),
    };
    crate::drive::hover(world, id)?;
    world.resource_mut::<Console>().settling = SETTLE_FRAMES;
    Ok(String::new())
}

pub(crate) fn pointer(world: &mut World, args: &[&str]) -> Reply {
    let aimed = super::camera::aimed(world, args);
    let placed = &mut world.resource_mut::<crate::pointing::Placed>().0;
    match (args, aimed) {
        ([], _) => Ok(placed.map_or("the window's".into(), |[x, y]| format!("{x} {y}"))),
        (["off"], _) => {
            *placed = None;
            Ok(String::new())
        }
        (_, Some(at)) => {
            *placed = Some(at?);
            Ok(String::new())
        }
        _ => Err(usage("pointer")),
    }
}

pub(crate) fn mouse(world: &mut World, args: &[&str]) -> Reply {
    let Some((chord, at)) = args.split_first() else {
        return Err(usage("mouse"));
    };
    let (held, button) = chord.rsplit_once('-').unwrap_or(("", chord));
    let button = match button {
        "left" => MouseButton::Left,
        "right" => MouseButton::Right,
        _ => return Err(usage("mouse")),
    };
    let mut keys = Vec::new();
    for key in held.split('-').filter(|k| !k.is_empty()) {
        keys.push(match key {
            "shift" => KeyCode::ShiftLeft,
            "ctrl" => KeyCode::ControlLeft,
            "alt" => KeyCode::AltLeft,
            _ => return Err(usage("mouse")),
        });
    }
    let lands = match at {
        [] => Lands::Anywhere,
        ["ui", id] => return click_ui(world, id, button, &keys),
        ["object", word] => Lands::On(word.to_string()),
        ["map", x, y] => Lands::Clear(format!("{x} {y}")),
        _ => return Err(usage("mouse")),
    };
    let click = Click {
        button,
        keys,
        lands,
    };
    if at.is_empty() {
        return click.press(world);
    }
    pointer(world, at)?;
    if crate::pointing::placed_out_of_view(world) {
        super::camera::look_at(world, at)?;
    }
    // Pressed once what's under the cursor has caught up with it.
    let mut console = world.resource_mut::<Console>();
    console.click = Some(click);
    console.settling = SETTLE_FRAMES;
    Ok(String::new())
}

/// Presses a button of the interface, by its id, with a mouse button.
fn click_ui(world: &mut World, id: &str, button: MouseButton, keys: &[KeyCode]) -> Reply {
    if !keys.is_empty() {
        return Err("a button is clicked with no keys held".into());
    }
    match button {
        MouseButton::Right => crate::drive::right_click(world, id)?,
        _ => crate::drive::click(world, id)?,
    }
    world.resource_mut::<Console>().settling = SETTLE_FRAMES;
    Ok(String::new())
}

/// A click `mouse` gives, and what it's to land on.
pub(super) struct Click {
    button: MouseButton,
    keys: Vec<KeyCode>,
    lands: Lands,
}

/// What a click on the map is to land on.
pub(super) enum Lands {
    /// Whatever's under the cursor.
    Anywhere,
    /// The thing a word names, by id or template.
    On(String),
    /// The ground, at the place named, with nothing standing on it there.
    Clear(String),
}

impl Click {
    /// Presses it where the cursor is, unless what it's to land on isn't
    /// what's under it there.
    pub(super) fn press(self, world: &mut World) -> Reply {
        if crate::pointing::placed_out_of_view(world) {
            return Err("the cursor is out of view; lookat it first".into());
        }
        if !matches!(self.lands, Lands::Anywhere) {
            // The match may have ended while the screen settled.
            let (Some(&under), Some(sim)) = (
                world.get_resource::<crate::Focus>(),
                world.get_resource::<crate::Sim>(),
            ) else {
                return Err("only during a match".into());
            };
            let sim = &sim.0;
            let player = world.get_resource::<crate::Local>().and_then(|l| l.0);
            match &self.lands {
                Lands::On(word) => {
                    let wanted = super::play::first_named(sim, player, word);
                    if wanted.is_none() || under.piece() != wanted {
                        return Err(format!(
                            "{word} isn't under the cursor: {}",
                            described(sim, under)
                        ));
                    }
                }
                // A click meant for the ground would be taken by what's on it.
                Lands::Clear(place) if under != crate::Focus::Nothing => {
                    return Err(format!("{place} isn't clear: {}", described(sim, under)));
                }
                _ => {}
            }
        }
        crate::drive::hold(world, &self.keys);
        crate::drive::mouse(world, self.button, bevy::input::ButtonState::Pressed);
        let mut console = world.resource_mut::<Console>();
        console.held.extend(self.keys);
        console.held_mouse = Some(self.button);
        console.settling = SETTLE_FRAMES;
        Ok(String::new())
    }
}

/// What the cursor's over, as a refused click says it.
fn described(sim: &tgsim::World, under: crate::Focus) -> String {
    match under {
        crate::Focus::Nothing => "nothing is".into(),
        crate::Focus::Flare(id) => format!("flare {} is", id),
        crate::Focus::Organization(r) => {
            let o = &sim.organizations[r];
            format!("organization {} {} is", o.template, o.id)
        }
        crate::Focus::Building(b) => {
            let b = &sim.buildings[b];
            format!("building {} {} is", b.template, b.id)
        }
    }
}

pub(crate) fn press(world: &mut World, args: &[&str]) -> Reply {
    let [chord] = args else {
        return Err(usage("press"));
    };
    let held = crate::drive::press(world, chord)?;
    let mut console = world.resource_mut::<Console>();
    console.held = held;
    console.settling = SETTLE_FRAMES;
    Ok(String::new())
}

pub(crate) fn ask(world: &mut World, args: &[&str]) -> Reply {
    if args.is_empty() {
        return Err(usage("ask"));
    }
    world.write_message(crate::intent::Intent(args.join(" ")));
    world.resource_mut::<Console>().settling = SETTLE_FRAMES;
    Ok(String::new())
}

pub(crate) fn wait(world: &mut World, args: &[&str]) -> Reply {
    let [seconds] = args else {
        return Err(usage("wait"));
    };
    let seconds = number(seconds).ok().filter(|s| (0.0..=600.0).contains(s));
    let seconds = seconds.ok_or("takes 0 to 600 seconds")?;
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    world.resource_mut::<Console>().until = Some(now + f64::from(seconds));
    Ok(String::new())
}

/// The match's schedule, which only a match under way carries out.
pub(super) fn skip_cutscene(world: &mut World, args: &[&str]) -> Reply {
    super::verbs::no_args(args)?;
    if !cutscene(world) {
        return Err("no scripted scene is playing".into());
    }
    let mut orders = playing(world)?;
    if !orders.skipping() {
        barred(&orders, &Action::Skip(true))?;
        orders.act(Action::Skip(true));
    }
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    world.resource_mut::<Console>().scene_since = Some(now);
    Ok(String::new())
}

/// Whether the match is playing a scripted scene.
pub(super) fn cutscene(world: &World) -> bool {
    world
        .get_resource::<crate::Sim>()
        .is_some_and(|s| s.0.triggers.cutscene)
}

pub(crate) fn playing(world: &mut World) -> Result<Mut<'_, Orders>, String> {
    let screen = world.get_resource::<State<Screen>>();
    if screen.is_none_or(|s| *s.get() != Screen::Match) {
        return Err("only during a match".into());
    }
    world.get_resource_mut::<Orders>().ok_or("no match".into())
}

pub(super) fn game_speed(world: &mut World, args: &[&str]) -> Reply {
    let mut orders = playing(world)?;
    match args {
        [] => Ok(format!("{}", orders.speeding())),
        [speed] => {
            let speed = number(speed)?;
            if !tgsim::SPEEDS.contains(&speed) {
                let (slowest, fastest) = tgsim::SPEEDS.into_inner();
                return Err(format!("takes {slowest} to {fastest}"));
            }
            barred(&orders, &Action::Speed(speed))?;
            orders.act(Action::Speed(speed));
            Ok(String::new())
        }
        _ => Err(usage("gamespeed")),
    }
}

pub(crate) fn ui_scale(world: &mut World, args: &[&str]) -> Reply {
    let drawn = world.resource::<UiScale>().0;
    let mut scale = world.resource_mut::<crate::ui_scale::UiScaleSetting>();
    match args {
        [] => Ok(format!("{} (drawn at {drawn})", scale.0)),
        [n] => {
            let n = number(n)?;
            if !crate::ui_scale::UI_SCALES.contains(&n) {
                let (low, high) = crate::ui_scale::UI_SCALES.into_inner();
                return Err(format!("takes {low} to {high}"));
            }
            scale.0 = n;
            Ok(String::new())
        }
        _ => Err(usage("uiscale")),
    }
}

pub(super) fn ui_tint(world: &mut World, args: &[&str]) -> Reply {
    let mut theme = world.resource_mut::<crate::ui::Theme>();
    match args {
        [] => {
            let [r, g, b, _] = theme.tint.to_srgba().to_f32_array();
            let [lr, lg, lb, _] = theme.light.to_srgba().to_f32_array();
            Ok(format!("{r} {g} {b} {lr} {lg} {lb}"))
        }
        [_, _, _] | [_, _, _, _, _, _] => {
            let parts = args
                .iter()
                .map(|a| number(a))
                .collect::<Result<Vec<_>, _>>()?;
            if !parts.iter().all(|c| (0.0..=1.0).contains(c)) {
                return Err("takes each part from 0 to 1".into());
            }
            theme.tint = Color::srgb(parts[0], parts[1], parts[2]);
            if let [_, _, _, r, g, b] = parts[..] {
                theme.light = Color::srgb(r, g, b);
            }
            Ok(String::new())
        }
        _ => Err(usage("uitint")),
    }
}

pub(crate) fn resolution(world: &mut World, args: &[&str]) -> Reply {
    let mut windows = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
    let Ok(mut window) = windows.single_mut(world) else {
        return Err("no window".into());
    };
    match args {
        [] => Ok(format!("{} {}", window.width(), window.height())),
        [w, h] => {
            let (w, h) = (number(w)?, number(h)?);
            if w < 1.0 || h < 1.0 {
                return Err("takes a width and height of at least 1".into());
            }
            window.resolution.set(w, h);
            Ok(String::new())
        }
        _ => Err(usage("resolution")),
    }
}

/// Changes a user setting to true or false.
pub(super) fn set(world: &mut World, args: &[&str]) -> Reply {
    let [name, value] = args else {
        return Err(usage("set"));
    };
    let on = match value.to_ascii_lowercase().as_str() {
        "true" | "1" => true,
        "false" | "0" => false,
        _ => return Err(format!("{value:?} isn't true or false")),
    };
    setting(world, name, Some(on))
}

/// Switches a user setting from true to false, or back.
pub(super) fn toggle_uvar(world: &mut World, args: &[&str]) -> Reply {
    let [name] = args else {
        return Err(usage("toggleuvar"));
    };
    setting(world, name, None)
}

/// Sets the user setting `name` to `on`, or switches it for `None`.
fn setting(world: &mut World, name: &str, on: Option<bool>) -> Reply {
    if name.eq_ignore_ascii_case(crate::subtitles::SETTING) {
        crate::subtitles::turn(world, on);
    } else if name.eq_ignore_ascii_case(crate::effects::DAMAGE_NUMBERS) {
        let mut numbers = world.resource_mut::<crate::effects::DamageNumbers>();
        numbers.0 = on.unwrap_or(!numbers.0);
    } else if name.eq_ignore_ascii_case("DevMode") {
        let mut dev_mode = world.resource_mut::<crate::DevMode>();
        dev_mode.0 = on.unwrap_or(!dev_mode.0);
    } else {
        return Err(format!("can't set {name}"));
    }
    Ok(String::new())
}

pub(super) fn game_pause(world: &mut World, args: &[&str]) -> Reply {
    let mut orders = playing(world)?;
    let pause = match args {
        [] => !orders.pausing(),
        ["1"] => true,
        ["0"] => false,
        _ => return Err(usage("gamepause")),
    };
    barred(&orders, &Action::Pause(pause))?;
    orders.act(Action::Pause(pause));
    if pause && let Some(mut display) = world.get_resource_mut::<crate::displays::Displays>() {
        display.keep_paused();
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_on_a_thing_is_refused_where_something_else_is_under_the_cursor() {
        let mut world = World::new();
        world.insert_resource(crate::Sim(crate::orders::testing::fresh()));
        world.insert_resource(crate::Local(Some(1)));
        world.insert_resource(crate::Focus::Organization(1));
        world.init_resource::<Console>();
        let click = |on: &str| Click {
            button: MouseButton::Left,
            keys: Vec::new(),
            lands: Lands::On(on.into()),
        };
        assert_eq!(
            click("1").press(&mut world),
            Err("1 isn't under the cursor: organization squad 3 is".into())
        );
        *world.resource_mut::<crate::Focus>() = crate::Focus::Nothing;
        assert_eq!(
            click("squad").press(&mut world),
            Err("squad isn't under the cursor: nothing is".into())
        );
        assert_eq!(
            click("tank").press(&mut world),
            Err("tank isn't under the cursor: nothing is".into())
        );
        world.remove_resource::<crate::Sim>();
        assert_eq!(
            click("squad").press(&mut world),
            Err("only during a match".into())
        );
    }

    #[test]
    fn a_click_on_the_ground_is_refused_where_a_thing_stands() {
        let mut world = World::new();
        world.insert_resource(crate::Sim(crate::orders::testing::fresh()));
        world.insert_resource(crate::Local(Some(1)));
        world.insert_resource(crate::Focus::Organization(1));
        world.init_resource::<Console>();
        let click = Click {
            button: MouseButton::Left,
            keys: Vec::new(),
            lands: Lands::Clear("10 20".into()),
        };
        assert_eq!(
            click.press(&mut world),
            Err("10 20 isn't clear: organization squad 3 is".into())
        );
    }
}
