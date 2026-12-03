//! The World War II mode: the screen that chooses a campaign, and the world
//! map it's played on, turn by turn. `docs/spec/world-war.toml` is what it's
//! built to; the rules are [`tgsim::metagame`]'s.
//!
//! Battles aren't played yet: an attack on a defended territory stays
//! pending, and the computer sides end their turns as they come.

use std::collections::HashMap;

use bevy::image::CompressedImageFormatSupport;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use tgdata::{DynamicCampaign, Id, MetaGameArmy, MetaGameMap, MgDivision, Strings};
use tgsim::metagame::{Arrival, Campaign, Place, Posted, Refusal, Side};

use crate::ui::{Font, Ink, SpawnButton, Surface, called, disabled, label, panel, toggle};
use crate::{Data, Screen, Seed, menu};

pub(crate) mod map;

pub struct WorldWarPlugin;

impl Plugin for WorldWarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Chosen>()
            .add_systems(OnEnter(Screen::WorldWar), arrive)
            .add_systems(
                Update,
                spawn_choices
                    .run_if(in_state(Screen::WorldWar))
                    .run_if(resource_changed::<Chosen>),
            )
            .add_plugins(map::WorldMapPlugin);
    }
}

/// The World War II mode's definitions, read the first time it's opened.
#[derive(Resource)]
pub(crate) struct Definitions {
    pub(crate) campaigns: Vec<DynamicCampaign>,
    pub(crate) maps: HashMap<Id, MetaGameMap>,
    pub(crate) armies: HashMap<Id, MetaGameArmy>,
    pub(crate) divisions: HashMap<Id, MgDivision>,
    /// Each side colour by id.
    pub(crate) colours: HashMap<Id, [f32; 3]>,
    /// Each technology's name, by id.
    pub(crate) technologies: HashMap<Id, String>,
}

impl Definitions {
    fn read(game: &tgdata::GameData) -> Self {
        Definitions {
            campaigns: game.dynamic_campaigns(),
            maps: game.metagame_maps(),
            armies: game.metagame_armies(),
            divisions: game.metagame_divisions(),
            colours: game.kingdom_colors(),
            technologies: (game.property_looks().iter())
                .map(|(id, look)| (id.clone(), look.name.clone()))
                .collect(),
        }
    }
}

/// The campaign the choose screen has picked, by its place in the list.
#[derive(Resource, Default)]
pub(crate) struct Chosen(pub(crate) usize);

/// A campaign being played, with what it was started from.
#[derive(Resource)]
pub(crate) struct WorldWar {
    pub(crate) campaign: Campaign,
    pub(crate) definition: DynamicCampaign,
    pub(crate) map: MetaGameMap,
    /// Each technology's name, by id.
    pub(crate) technologies: HashMap<Id, String>,
    /// The lines posted so far, oldest first.
    pub(crate) log: Vec<Line>,
}

/// A line in the campaign's log.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub(crate) kind: LineKind,
    pub(crate) text: String,
}

/// The kinds of line, as the message types name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineKind {
    Event,
    Battle,
    Purchase,
    Movement,
    Error,
}

/// How many lines the history keeps.
const HISTORY: usize = 50;

impl WorldWar {
    /// Starts the campaign `definition` from its beginning.
    pub(crate) fn start(
        definitions: &Definitions,
        definition: &DynamicCampaign,
        seed: u64,
    ) -> Result<WorldWar, String> {
        let map = (definitions.maps.get(&definition.map))
            .ok_or_else(|| format!("{}: no map {}", definition.id, definition.map))?;
        let campaign = Campaign::new(
            definition,
            map,
            &definitions.armies,
            &definitions.divisions,
            seed,
        )?;
        Ok(WorldWar {
            campaign,
            definition: definition.clone(),
            map: map.clone(),
            technologies: definitions.technologies.clone(),
            log: Vec::new(),
        })
    }

    /// The side the player plays.
    pub(crate) fn player(&self) -> Side {
        self.campaign.rules.player
    }

    /// Takes what the campaign's posted into the log, worded with
    /// `strings`, those of kinds `shown` leaves out dropped.
    pub(crate) fn log_posted(&mut self, strings: &Strings, shown: impl Fn(LineKind) -> bool) {
        for posted in self.campaign.take_posted() {
            let Some(line) = worded(&self.campaign, strings, &self.technologies, &posted) else {
                continue;
            };
            if shown(line.kind) {
                self.log.push(line);
            }
        }
        let over = self.log.len().saturating_sub(HISTORY);
        self.log.drain(..over);
    }

    /// Carries out an order, and logs what comes of it.
    pub(crate) fn tell<T>(
        &mut self,
        strings: &Strings,
        order: impl FnOnce(&mut Campaign) -> T,
    ) -> T {
        let done = order(&mut self.campaign);
        self.log_posted(strings, |kind| kind != LineKind::Movement);
        done
    }

    /// A territory's name.
    pub(crate) fn territory_name(&self, place: Place) -> &str {
        &self.campaign.rules.territories[place].name
    }

    /// A side's name.
    pub(crate) fn side_name(&self, side: Side) -> &str {
        &self.campaign.rules.sides[side].name
    }

    /// The colour a side is drawn in, as its campaign entry names it.
    pub(crate) fn colour(&self, definitions: &Definitions, side: Side) -> [f32; 3] {
        let id = self
            .definition
            .kingdoms
            .get(side)
            .and_then(|k| k.color.as_ref());
        id.and_then(|id| definitions.colours.get(id).copied())
            .unwrap_or([1.0; 3])
    }
}

/// The month and year a round falls in as the game shows it, e.g. "Dec 41".
pub(crate) fn date_label((month, year): (u32, i32)) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS[(month as usize).clamp(1, 12) - 1];
    format!("{month} {:02}", year.rem_euclid(100))
}

/// `format` with each `%s` filled from `words` in turn.
fn fill(format: &str, words: &[&str]) -> String {
    let mut out = format.to_string();
    for w in words {
        out = out.replacen("%s", w, 1);
    }
    out
}

/// What's posted, as the log words it; none for what it doesn't show.
pub(crate) fn worded(
    c: &Campaign,
    strings: &Strings,
    technologies: &HashMap<Id, String>,
    posted: &Posted,
) -> Option<Line> {
    let said = |key: &str, or: &str| strings.or(key, or);
    let side = |s: Side| c.rules.sides[s].name.clone();
    let place = |p: Place| c.rules.territories[p].name.clone();
    let army = |id| {
        c.army(id)
            .map_or(String::new(), |a| c.army_type(a).name.clone())
    };
    let (kind, text) = match posted {
        Posted::EndsTurn(s) => (
            LineKind::Event,
            fill(&said("metagame_end_turn|s", "%s ends turn"), &[&side(*s)]),
        ),
        Posted::BoughtTechnology(s, t) => (
            LineKind::Purchase,
            fill(
                &said("metagame_purchased_technology|ss", "%s purchased %s"),
                &[&side(*s), &technology_name(technologies, t)],
            ),
        ),
        Posted::BoughtArmy(s, a) => {
            let name = c
                .rules
                .armies
                .get(a)
                .map_or(a.to_string(), |t| t.name.clone());
            (
                LineKind::Purchase,
                fill(
                    &said("metagame_purchased_army|ss", "%s purchased %s"),
                    &[&side(*s), &name],
                ),
            )
        }
        Posted::Upgraded(s, d) => {
            let name = (c.rules.divisions.get(d)).map_or(d.to_string(), |d| d.name.clone());
            (
                LineKind::Purchase,
                fill(
                    &said("metagame_purchased_upgrade|ss", "%s upgraded army with %s"),
                    &[&side(*s), &name],
                ),
            )
        }
        Posted::Moved {
            side: s,
            to,
            arrival,
            ..
        } => {
            let (key, or) = match arrival {
                Arrival::Friendly => ("metagame_army_move|ss", "%s moves into %s"),
                Arrival::Undefended => (
                    "metagame_army_attack_unoccupied|ss",
                    "%s moves into undefended %s",
                ),
                Arrival::Defended => (
                    "metagame_army_attack_occupied|ss",
                    "%s moves into %s in preparation for battle",
                ),
            };
            (
                LineKind::Movement,
                fill(&said(key, or), &[&side(*s), &place(*to)]),
            )
        }
        Posted::Settled {
            attacker,
            place: p,
            owner,
            capital,
            won,
        } => {
            let (key, or) = match (owner, capital, won) {
                (Some(_), true, true) => (
                    "metagame_capital_captured_enemy|ss",
                    "%s captures the capital of %s",
                ),
                (Some(_), true, false) => (
                    "metagame_capital_defended_enemy|ss",
                    "%s attack in %s failed",
                ),
                (Some(_), false, true) => {
                    ("metagame_territory_captured_enemy|ss", "%s captured %s")
                }
                (Some(_), false, false) => (
                    "metagame_territory_defended_enemy|ss",
                    "%s attack in %s failed",
                ),
                (None, _, true) => ("metagame_territory_captured_neutral|ss", "%s captured %s"),
                (None, _, false) => (
                    "metagame_territory_defended_neutral|ss",
                    "%s attack in %s failed",
                ),
            };
            let second = match (owner, capital, won) {
                (Some(o), true, true) => side(*o),
                _ => place(*p),
            };
            (
                LineKind::Battle,
                fill(&said(key, or), &[&side(*attacker), &second]),
            )
        }
        Posted::Refused(s, refusal) => {
            // Only the player sees their own.
            if *s != c.rules.player {
                return None;
            }
            (LineKind::Error, refused(c, strings, refusal, &army))
        }
    };
    Some(Line { kind, text })
}

/// What a refusal says.
fn refused(
    c: &Campaign,
    strings: &Strings,
    refusal: &Refusal,
    army: &dyn Fn(u32) -> String,
) -> String {
    let said = |key: &str, or: &str| strings.or(key, or);
    let place = |p: Place| c.rules.territories[p].name.clone();
    match refusal {
        Refusal::NotOwned(a, s) => fill(
            &said(
                "metagame_error_army_not_owned|ss",
                "%s does not belong to %s",
            ),
            &[&army(*a), &c.rules.sides[*s].name],
        ),
        Refusal::CannotMove(a) => fill(
            &said("metagame_error_army_cannot_move|s", "%s cannot be moved"),
            &[&army(*a)],
        ),
        Refusal::CannotReach(a, p) => fill(
            &said(
                "metagame_error_army_cannot_move_to|ss",
                "%s cannot move to %s",
            ),
            &[&army(*a), &place(*p)],
        ),
        Refusal::NotFriendly(p) => fill(
            &said(
                "metagame_error_friendly_territory_required|s",
                "%s is not a friendly territory",
            ),
            &[&place(*p)],
        ),
        Refusal::NotEnemy(p) => fill(
            &said(
                "metagame_error_enemy_territory_required|s",
                "%s is not an enemy territory",
            ),
            &[&place(*p)],
        ),
        Refusal::NoAttacksLeft => said(
            "metagame_error_no_attacks_left",
            "No more attacks available this turn",
        ),
        Refusal::PendingElsewhere => said(
            "metagame_error_existing_pending_battle",
            "An army has already moved into a different enemy territory",
        ),
        Refusal::InsufficientMoney => said(
            "metagame_error_insufficient_resources",
            "Insufficient resources for purchase",
        ),
        Refusal::NoCapital => said(
            "metagame_error_purchase_unowned_capital",
            "Capital required to purchase armies",
        ),
    }
}

/// A technology's name.
pub(crate) fn technology_name(technologies: &HashMap<Id, String>, id: &Id) -> String {
    technologies
        .get(id)
        .cloned()
        .unwrap_or_else(|| id.to_string())
}

/// Reads the definitions the first time, and picks the first campaign.
fn arrive(
    mut commands: Commands,
    data: Res<Data>,
    definitions: Option<Res<Definitions>>,
    mut chosen: ResMut<Chosen>,
) {
    commands.spawn((Camera2d, DespawnOnExit(Screen::WorldWar)));
    if definitions.is_none() {
        commands.insert_resource(Definitions::read(&data.0));
    }
    // Laid out again as it's set.
    chosen.set_changed();
}

/// Everything on the choose screen, laid out again as the choice changes.
#[derive(Component)]
struct ChooseScreen;

#[derive(Component)]
struct CampaignChoice(usize);

/// A picture's archive path, `%s` standing for a folder named after the
/// screen's width, which the data has at 1024 or not at all.
fn picture(game: &tgdata::GameData, path: &str) -> Option<String> {
    let path = format!("MetaGame/{path}");
    [path.replace("%s", "1024"), path.replace("%s/", "")]
        .into_iter()
        .find(|p| game.exists(p))
}

fn spawn_choices(
    mut commands: Commands,
    definitions: Option<Res<Definitions>>,
    chosen: Res<Chosen>,
    data: Res<Data>,
    shown: Query<Entity, With<ChooseScreen>>,
    mut images: ResMut<Assets<Image>>,
    formats: Res<CompressedImageFormatSupport>,
) {
    let Some(definitions) = definitions else {
        return;
    };
    shown.iter().for_each(|e| commands.entity(e).despawn());
    let game = &data.0;
    let strings = game.strings();
    let said = crate::ui::said(&strings);
    let mut image = |path: Option<&str>| {
        let path = picture(game, path?)?;
        crate::ui::read_image(game, &path, formats.0).map(|i| images.add(i))
    };
    let root = commands
        .spawn((
            DespawnOnExit(Screen::WorldWar),
            ChooseScreen,
            Node {
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(16)),
                column_gap: px(16),
                ..default()
            },
        ))
        .id();
    let column = |commands: &mut Commands, width: Option<f32>| {
        let node = Node {
            // The middle takes what the others leave it, whatever its
            // picture's size.
            width: width.map_or(px(0), px),
            flex_grow: if width.is_some() { 0.0 } else { 1.0 },
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(8),
            ..default()
        };
        commands
            .spawn((ChildOf(root), panel(Surface::Panel, node)))
            .id()
    };
    let left = column(&mut commands, Some(280.0));
    commands.spawn((
        label(
            said("metagame_campaign_name", "World War II"),
            Font::Heading,
            Ink::Body,
        ),
        ChildOf(left),
    ));
    for (i, c) in definitions.campaigns.iter().enumerate() {
        let when = |w: &str| c.button.iter().find(|(when, _)| states(when) == states(w));
        let looks = when("UNSELECTED + UNFOCUSED").map(|(_, t)| t.as_str());
        let entry = commands
            .spawn((
                toggle(c.name.clone(), Font::Large),
                called(format!("worldwar.campaign.{}", c.id)),
                CampaignChoice(i),
                ChildOf(left),
            ))
            .insert(crate::ui::Chosen(i == chosen.0))
            .observe(choose)
            .id();
        if let Some(handle) = image(looks) {
            let picture = commands
                .spawn((
                    ImageNode::new(handle),
                    Node {
                        width: px(64),
                        height: px(48),
                        margin: UiRect::right(px(8)),
                        ..default()
                    },
                ))
                .id();
            commands
                .entity(entry)
                .insert_children(0, &[picture])
                .insert(Node {
                    align_items: AlignItems::Center,
                    ..crate::ui::card(crate::ui::padded())
                });
        }
    }
    let middle = column(&mut commands, None);
    if let Some(c) = definitions.campaigns.get(chosen.0) {
        if let Some(handle) = image(c.background.as_deref()) {
            commands.spawn((
                ImageNode::new(handle),
                // Its height follows its width, keeping the picture's shape.
                Node {
                    width: percent(100),
                    ..default()
                },
                ChildOf(middle),
            ));
        }
        commands.spawn((
            label(c.description.clone(), Font::Body, Ink::Body),
            ChildOf(middle),
        ));
    }
    let right = commands
        .spawn((
            ChildOf(root),
            Node {
                width: px(240),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::End,
                row_gap: px(12),
                ..default()
            },
        ))
        .id();
    if !definitions.campaigns.is_empty() {
        commands.spawn_button(
            right,
            said(
                "choose_dynamic_campaign_MenuButtonPanel_NewButton_Client_View_text",
                "Launch",
            ),
            Font::Large,
            "worldwar.launch",
            launch,
        );
    }
    // Saving isn't there yet.
    let load = said(
        "choose_dynamic_campaign_MenuButtonPanel_LoadButton_Client_View_text",
        "Load",
    );
    commands.spawn((disabled(load, Font::Large), ChildOf(right)));
    commands.spawn_button(
        right,
        said(
            "choose_dynamic_campaign_MenuButtonPanel_ExitButton_Client_View_text",
            "Exit",
        ),
        Font::Large,
        "worldwar.exit",
        menu::open(menu::MenuPage::NewGame),
    );
}

/// The states a `when` names, in order, for comparing two.
fn states(when: &str) -> Vec<String> {
    let mut out: Vec<String> = (when.split('+'))
        .map(|s| s.trim().to_ascii_uppercase())
        .collect();
    out.sort();
    out
}

fn choose(activate: On<Activate>, choices: Query<&CampaignChoice>, mut chosen: ResMut<Chosen>) {
    if let Ok(CampaignChoice(i)) = choices.get(activate.entity) {
        chosen.0 = *i;
    }
}

/// Starts the chosen campaign and opens its map.
fn launch(_: On<Activate>, mut commands: Commands) {
    commands.queue(|world: &mut World| {
        if let Err(e) = start(world) {
            warn!("World War II: {e}");
        }
    });
}

/// Starts the chosen campaign, as Launch does.
pub(crate) fn start(world: &mut World) -> Result<(), String> {
    let chosen = world.resource::<Chosen>().0;
    let seed = world.resource::<Seed>().get();
    let definitions = world
        .get_resource::<Definitions>()
        .ok_or("the campaigns aren't read yet")?;
    let definition = (definitions.campaigns.get(chosen)).ok_or("no campaign chosen")?;
    let war = WorldWar::start(definitions, definition, seed)?;
    world.insert_resource(war);
    world
        .resource_mut::<NextState<Screen>>()
        .set(Screen::WorldMap);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_show_as_month_and_year() {
        assert_eq!(date_label((12, 1941)), "Dec 41");
        assert_eq!(date_label((1, 1943)), "Jan 43");
        assert_eq!(date_label((6, 2005)), "Jun 05");
    }

    #[test]
    fn button_states_match_in_any_order() {
        assert_eq!(states("SELECTED + FOCUSED"), states("focused+selected"));
        assert_ne!(states("SELECTED"), states("UNSELECTED"));
    }

    #[test]
    fn formats_are_filled_in_order() {
        assert_eq!(
            fill("%s moves into %s", &["USA", "Hawaii"]),
            "USA moves into Hawaii"
        );
    }
}
