//! The World War II mode's definitions, from the files under `MetaGame/`:
//! its campaigns and their sides, the world map's territories and links,
//! the armies that stand on it and the divisions they're made of.

use std::collections::HashMap;

use crate::strings::localized;
use crate::{GameData, Id, Strings, defs};

/// A campaign of the World War II mode.
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicCampaign {
    pub id: Id,
    pub name: String,
    pub description: String,
    /// The side the player plays.
    pub player: Id,
    /// The month (from 1) and year of its first round.
    pub month: u32,
    pub year: i32,
    /// Which losing armies a battle destroys, attacking and defending.
    pub attacking_destroy: Destroy,
    pub defending_destroy: Destroy,
    /// The [`MetaGameMap`] it's played on.
    pub map: Id,
    /// The video before it starts, by archive path.
    pub intro: Option<String>,
    /// The choose screen's picture behind it, by archive path with a `%s`
    /// for a folder named after the screen's width.
    pub background: Option<String>,
    /// Its button's pictures, each with the states it's drawn in.
    pub button: Vec<(String, String)>,
    /// Its sides, in the order they take their turns.
    pub kingdoms: Vec<CampaignKingdom>,
    pub teams: Vec<CampaignTeam>,
}

/// Which of a battle's losing armies are destroyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Destroy {
    /// None, but those with nowhere to retreat.
    #[default]
    None,
    /// The first in the territory's list.
    First,
    Weakest,
    Strongest,
    /// By the summed cost of their divisions.
    LeastExpensive,
    MostExpensive,
    Random,
    All,
}

impl Destroy {
    fn named(name: Option<&str>) -> Destroy {
        let name = name.map(str::trim).unwrap_or("");
        let is = |s: &str| name.eq_ignore_ascii_case(s);
        match () {
            _ if is("first") => Destroy::First,
            _ if is("weakest") => Destroy::Weakest,
            _ if is("strongest") => Destroy::Strongest,
            _ if is("least_expensive") => Destroy::LeastExpensive,
            _ if is("most_expensive") => Destroy::MostExpensive,
            _ if is("random") => Destroy::Random,
            _ if is("all") => Destroy::All,
            _ => Destroy::None,
        }
    }
}

/// One of a campaign's sides.
#[derive(Debug, Clone, PartialEq)]
pub struct CampaignKingdom {
    pub id: Id,
    pub name: String,
    pub nation: Option<Id>,
    /// Its capital, a territory.
    pub capital: Option<Id>,
    /// Its colour's id, as [`GameData::kingdom_colors`] has them.
    pub color: Option<Id>,
    /// The computer player it plays battles with, and the map.
    pub sai: Option<Id>,
    pub mgai: Option<Id>,
    /// The videos of its win and behind it on the choose screen.
    pub win_video: Option<String>,
    pub background_video: Option<String>,
    pub icon: Option<String>,
    pub starting_money: i64,
    /// Money it's given in battles on land and on water.
    pub stockpile_bonus: Vec<(Id, f32)>,
    pub water_stockpile_bonus: Vec<(Id, f32)>,
    /// How many enemies have to have lost their capitals for it to win.
    pub capital_captures: u32,
    /// The territories it starts with, in the order listed.
    pub territories: Vec<StartingTerritory>,
    pub shop: Shop,
}

/// A territory a side starts with.
#[derive(Debug, Clone, PartialEq)]
pub struct StartingTerritory {
    pub id: Id,
    /// The side it goes back to when that side or an ally takes it.
    pub liberates_to: Option<Id>,
    /// The templates of the armies there.
    pub armies: Vec<Id>,
}

/// What a side can buy, each with its cost, in the order listed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shop {
    pub technologies: Vec<(Id, i64)>,
    pub armies: Vec<(Id, i64)>,
    pub divisions: Vec<(Id, i64)>,
}

/// Sides that are allies.
#[derive(Debug, Clone, PartialEq)]
pub struct CampaignTeam {
    pub id: Id,
    pub name: String,
    pub kingdoms: Vec<Id>,
}

/// The World War II map.
#[derive(Debug, Clone, PartialEq)]
pub struct MetaGameMap {
    pub id: Id,
    pub name: String,
    pub size: [f32; 2],
    pub minimap: Option<String>,
    pub minimap_blend: f32,
    /// In the map's order.
    pub territories: Vec<Territory>,
}

/// One of the map's territories.
#[derive(Debug, Clone, PartialEq)]
pub struct Territory {
    pub id: Id,
    pub name: String,
    /// The template of the thing it's drawn as.
    pub object: Option<Id>,
    pub location: [f32; 2],
    pub bounds: [[f32; 2]; 2],
    pub kind: TerritoryKind,
    pub production: i64,
    /// The battle map, and its defending side.
    pub battle_map: Option<Id>,
    pub defender_slot: Option<Id>,
    pub minimap_alpha: Option<u8>,
    pub links: Vec<Link>,
    /// Where its armies stand, from its location.
    pub slots: Vec<[f32; 2]>,
    /// How far apart armies past its slots stand.
    pub spacing: f32,
}

/// What a territory is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerritoryKind {
    /// Owned, entered and fought over.
    Normal,
    /// A second picture of the territory its one link names.
    Alias,
    Neutral,
    Background,
}

/// A link from one territory to another.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub territory: Id,
    /// The battle map's side an attack across it takes.
    pub attacker_slot: Option<Id>,
    /// Where an army going across passes.
    pub via: Vec<[f32; 2]>,
}

/// A division an army can have.
#[derive(Debug, Clone, PartialEq)]
pub struct MgDivision {
    pub id: Id,
    pub name: String,
    pub icon: Option<String>,
    pub tooltip: String,
    pub upgrade_tooltip: String,
    pub damage: f32,
    /// The units it brings to battles on land and on water.
    pub rts_actor: Option<Id>,
    pub rts_water_actor: Option<Id>,
    /// Its place among an army's divisions in the interface.
    pub icon_location: u32,
    /// What it gives its side in battle.
    pub technologies: Vec<Id>,
    /// The divisions an army needs before it can have this one.
    pub prerequisites: Vec<Id>,
}

/// An army type: a template with a [`defs::MetaGameComponent`].
#[derive(Debug, Clone, PartialEq)]
pub struct MetaGameArmy {
    pub id: Id,
    pub name: String,
    pub icon: Option<String>,
    /// Links it can cross in a turn.
    pub movement: u32,
    pub damage: f32,
    pub matching_preference: i32,
    pub capturable: bool,
    pub upgradable: bool,
    pub tooltip: String,
    /// The divisions it starts with, each once.
    pub divisions: Vec<Id>,
    pub rts_actor: Option<Id>,
    pub rts_water_actor: Option<Id>,
    pub stockpile_bonus: Vec<(Id, f32)>,
    pub water_stockpile_bonus: Vec<(Id, f32)>,
}

impl GameData {
    /// The World War II campaigns, in the order the choose screen lists them.
    pub fn dynamic_campaigns(&self) -> Vec<DynamicCampaign> {
        let strings = self.strings();
        let read: Vec<defs::DynamicCampaign> = self.read_all(metagame, "DynamicCampaign");
        (read.into_iter())
            .filter_map(|c| campaign(c, &strings))
            .collect()
    }

    /// The World War II maps, by id.
    pub fn metagame_maps(&self) -> HashMap<Id, MetaGameMap> {
        let strings = self.strings();
        let read: Vec<defs::MgMap> = self.read_all(metagame, "MGMap");
        (read.into_iter())
            .filter_map(|m| world_map(m, &strings))
            .map(|m| (m.id.clone(), m))
            .collect()
    }

    /// The divisions armies can have, by id.
    pub fn metagame_divisions(&self) -> HashMap<Id, MgDivision> {
        let strings = self.strings();
        let read: Vec<defs::MgDivision> = self.read_all(metagame, "MGDivision");
        (read.into_iter())
            .filter_map(|d| division(d, &strings))
            .map(|d| (d.id.clone(), d))
            .collect()
    }

    /// The army types, by template id.
    pub fn metagame_armies(&self) -> HashMap<Id, MetaGameArmy> {
        let strings = self.strings();
        let views = self.views();
        let mut out = HashMap::new();
        for t in &self.definitions().things {
            let Some(c) = &t.thing.meta_game_component else {
                continue;
            };
            let icon = (views.get(&t.id).and_then(Option::as_ref)).and_then(|v| v.icon.clone());
            out.insert(t.id.clone(), army(&t.id, &t.thing, c, icon, &strings));
        }
        out
    }
}

/// Whether a file, by its lower-case path, has the World War II mode's
/// definitions.
fn metagame(path: &str) -> bool {
    path.starts_with("metagame/") || path.starts_with("templates/")
}

fn said(strings: &Strings, key: Option<&str>) -> String {
    localized(strings, key).unwrap_or_default()
}

fn money(resources: Option<&defs::Resources>) -> Vec<(Id, f32)> {
    (resources.into_iter())
        .flat_map(|r| r.amounts())
        .map(|(id, amount)| (id.clone(), amount))
        .collect()
}

fn ids(listed: Vec<defs::Listed>) -> Vec<Id> {
    let mut out: Vec<Id> = Vec::new();
    for id in listed.into_iter().filter_map(|l| crate::not_null(l.ids)) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn priced(listed: Vec<defs::Priced>) -> Vec<(Id, i64)> {
    (listed.into_iter())
        .filter_map(|p| Some((crate::not_null(p.ids)?, p.cost.unwrap_or(0))))
        .collect()
}

fn path(value: Option<String>) -> Option<String> {
    let value = value?;
    crate::named(value.trim().trim_start_matches('/')).map(str::to_string)
}

fn campaign(c: defs::DynamicCampaign, strings: &Strings) -> Option<DynamicCampaign> {
    let id = c.ids?;
    let kingdoms = (c.kingdom.into_iter())
        .filter_map(|k| kingdom(k, strings))
        .collect();
    let teams = (c.team.into_iter())
        .filter_map(|t| {
            Some(CampaignTeam {
                name: said(strings, t.name.as_deref()),
                id: t.ids?,
                kingdoms: ids(t.kingdom),
            })
        })
        .collect();
    let button = (c.choose_button_ve.into_iter())
        .filter_map(|b| Some((b.when?, path(b.texture)?)))
        .collect();
    Some(DynamicCampaign {
        name: localized(strings, c.name.as_deref()).unwrap_or_else(|| id.to_string()),
        description: said(strings, c.description.as_deref()),
        player: c.default_kingdom?,
        month: c.initial_month.unwrap_or(1).clamp(1, 12),
        year: c.initial_year.unwrap_or(0),
        attacking_destroy: Destroy::named(c.attacking_destroy_behavior.as_deref()),
        defending_destroy: Destroy::named(c.defending_destroy_behavior.as_deref()),
        map: c.map_ids?,
        intro: path(c.cinematic_intro),
        background: path(c.choose_background_texture),
        button,
        kingdoms,
        teams,
        id,
    })
}

fn kingdom(k: defs::CampaignKingdom, strings: &Strings) -> Option<CampaignKingdom> {
    let id = k.ids?;
    let territories = (k.territory.into_iter())
        .filter_map(|t| {
            Some(StartingTerritory {
                id: t.ids?,
                liberates_to: crate::not_null(t.liberates_to),
                armies: (t.actor.into_iter())
                    .filter_map(|a| crate::not_null(a.ids))
                    .collect(),
            })
        })
        .collect();
    let shop = k.shop.map_or_else(Shop::default, |s| Shop {
        technologies: priced(s.technology),
        armies: priced(s.actor),
        divisions: priced(s.division),
    });
    Some(CampaignKingdom {
        name: localized(strings, k.name.as_deref()).unwrap_or_else(|| id.to_string()),
        nation: crate::not_null(k.nation_ids),
        capital: crate::not_null(k.capital_ids),
        color: crate::not_null(k.color_ids),
        sai: crate::not_null(k.sai_ids),
        mgai: crate::not_null(k.mgai_ids),
        win_video: path(k.cinematic_win),
        background_video: path(k.nation_selection_screen_background_video),
        icon: path(k.icon),
        starting_money: k.starting_resources.unwrap_or(0),
        stockpile_bonus: money(k.stockpile_bonus.as_ref()),
        water_stockpile_bonus: money(k.water_stockpile_bonus.as_ref()),
        // The last listed, as a template's own come after those it takes.
        capital_captures: (k.objective.iter().rev())
            .find_map(|o| o.capital_captures)
            .unwrap_or(0),
        territories,
        shop,
        id,
    })
}

fn world_map(m: defs::MgMap, strings: &Strings) -> Option<MetaGameMap> {
    let id = m.ids?;
    Some(MetaGameMap {
        name: localized(strings, m.name.as_deref()).unwrap_or_else(|| id.to_string()),
        size: [m.width.unwrap_or(0.0), m.height.unwrap_or(0.0)],
        minimap: path(m.minimap_texture),
        minimap_blend: m.minimap_blend_amount.unwrap_or(0.0),
        territories: (m.territory.into_iter())
            .filter_map(|t| territory(t, strings))
            .collect(),
        id,
    })
}

fn territory(t: defs::MgTerritory, strings: &Strings) -> Option<Territory> {
    let id = t.ids?;
    let kind = match t.kind.as_deref().map(str::trim) {
        Some(k) if k.eq_ignore_ascii_case("ALIAS") => TerritoryKind::Alias,
        Some(k) if k.eq_ignore_ascii_case("NEUTRAL") => TerritoryKind::Neutral,
        Some(k) if k.eq_ignore_ascii_case("BACKGROUND") => TerritoryKind::Background,
        _ => TerritoryKind::Normal,
    };
    let links = (t.link.into_iter())
        .filter_map(|l| {
            Some(Link {
                territory: crate::not_null(l.territory_ids)?,
                attacker_slot: crate::not_null(l.rmc_attacker_ids),
                via: l
                    .intermediate_point
                    .iter()
                    .filter_map(|p| p.location)
                    .collect(),
            })
        })
        .collect();
    let location = t.location.unwrap_or_default();
    Some(Territory {
        name: localized(strings, t.name.as_deref()).unwrap_or_else(|| id.to_string()),
        object: crate::not_null(t.object_ids),
        location,
        bounds: [
            t.bounds_min.unwrap_or(location),
            t.bounds_max.unwrap_or(location),
        ],
        kind,
        production: t.production.unwrap_or(0),
        battle_map: crate::not_null(t.rmc_ids),
        defender_slot: crate::not_null(t.rmc_defender_ids),
        minimap_alpha: t.minimap_alpha,
        links,
        slots: t.actor_slot.iter().filter_map(|s| s.location).collect(),
        spacing: t.actor_spacing_distance.unwrap_or(0.0),
        id,
    })
}

fn division(d: defs::MgDivision, strings: &Strings) -> Option<MgDivision> {
    let id = d.ids?;
    Some(MgDivision {
        name: localized(strings, d.name.as_deref()).unwrap_or_else(|| id.to_string()),
        icon: path(d.icon).map(|p| format!("MetaGame/{p}")),
        tooltip: said(strings, d.tooltip.as_deref()),
        upgrade_tooltip: said(strings, d.upgrade_tooltip.as_deref()),
        damage: d.damage.unwrap_or(0.0),
        rts_actor: crate::not_null(d.rts_actor_ids),
        rts_water_actor: crate::not_null(d.rts_water_actor_ids),
        icon_location: d.icon_location.unwrap_or(0),
        technologies: ids(d.technology),
        prerequisites: ids(d.division_pre_req),
        id,
    })
}

fn army(
    id: &Id,
    thing: &defs::Thing,
    c: &defs::MetaGameComponent,
    icon: Option<String>,
    strings: &Strings,
) -> MetaGameArmy {
    MetaGameArmy {
        id: id.clone(),
        name: localized(strings, thing.name.as_deref()).unwrap_or_else(|| id.to_string()),
        icon,
        movement: c.movement.unwrap_or(0),
        damage: c.damage.unwrap_or(0.0),
        matching_preference: c.division_matching_preference.unwrap_or(0),
        capturable: c.capturable.unwrap_or(false),
        upgradable: c.upgradable.unwrap_or(true),
        tooltip: said(strings, c.tooltip.as_deref()),
        divisions: ids(c.division.clone()),
        rts_actor: crate::not_null(c.rts_actor_ids.clone()),
        rts_water_actor: crate::not_null(c.rts_water_actor_ids.clone()),
        stockpile_bonus: money(c.stockpile_bonus.as_ref()),
        water_stockpile_bonus: money(c.water_stockpile_bonus.as_ref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The blocks of `kind` in `text`, read as `T`.
    fn read<T: serde::de::DeserializeOwned + 'static>(text: &str, kind: &str) -> Vec<T> {
        let files = [("m.tgi".to_string(), tgi::parse(text))];
        let scoped = crate::scoped(&files);
        scoped.iter().flat_map(|f| f.read::<T>(kind)).collect()
    }

    fn strings() -> Strings {
        [("usa".to_string(), "USA".to_string())]
            .into_iter()
            .collect()
    }

    #[test]
    fn campaigns_are_read_with_their_sides_teams_and_shops() {
        let text = "[Template Side]\n{\n\tint starting_resources = 50\n\
                    \t[list Objective]\n\t{\n\t\tint capital_captures = 2\n\t}\n}\n\
                    [DynamicCampaign]\n{\n\tids = usa_campaign\n\tname = \"#usa\"\n\
                    \tdefault_kingdom = kingdom_usa\n\tinitial_month = 12\n\
                    \tinitial_year = 1941\n\tattacking_destroy_behavior = weakest\n\
                    \tmap_ids = worldmap\n\tcinematic_intro = /Video/USAIntro.bik\n\
                    \t[ChooseButtonVE]\n\twhen = SELECTED\n\ttexture = A/%s/B.png\n\
                    \t[Kingdom Template=Side]\n\t{\n\t\tids = kingdom_usa\n\t\tname = \"#usa\"\n\
                    \t\tcapital_ids = EasternUnitedStates1\n\t\tcolor_ids = blue\n\
                    \t\t[Objective]\n\t\t{\n\t\t\tcapital_captures = 3\n\t\t}\n\
                    \t\t[Territory]\n\t\t{\n\t\t\tids = EasternUnitedStates1\n\
                    \t\t\tliberates_to = kingdom_usa\n\t\t\t[Actor]\n\t\t\tids = mg_usa_capital\n\
                    \t\t\t[Actor]\n\t\t\tids = mg_usa_army_infantry\n\t\t}\n\
                    \t\t[Territory]\n\t\t{\n\t\t\tids = Hawaii\n\t\t\tliberates_to = null\n\t\t}\n\
                    \t\t[Shop]\n\t\t{\n\t\t\t[Actor]\n\t\t\tids = mg_usa_army_infantry\n\
                    \t\t\tcost = 25\n\t\t\t[Division]\n\t\t\tids = usa_division_air\n\
                    \t\t\tcost = 100\n\t\t}\n\t}\n\
                    \t[Team]\n\t{\n\t\tids = allies\n\t\t[Kingdom]\n\t\tids = kingdom_usa\n\t}\n}\n";
        let campaigns: Vec<DynamicCampaign> = read(text, "DynamicCampaign")
            .into_iter()
            .filter_map(|c| campaign(c, &strings()))
            .collect();
        let [c] = &campaigns[..] else {
            panic!("{campaigns:?}");
        };
        assert_eq!((c.name.as_str(), c.month, c.year), ("USA", 12, 1941));
        assert_eq!(c.player, Id::from("KINGDOM_USA"));
        assert_eq!(c.attacking_destroy, Destroy::Weakest);
        assert_eq!(c.defending_destroy, Destroy::None);
        assert_eq!(c.intro.as_deref(), Some("Video/USAIntro.bik"));
        assert_eq!(
            c.button,
            [("SELECTED".to_string(), "A/%s/B.png".to_string())]
        );
        let usa = &c.kingdoms[0];
        assert_eq!((usa.starting_money, usa.capital_captures), (50, 3));
        assert_eq!(usa.capital, Some(Id::from("EasternUnitedStates1")));
        let [capital, hawaii] = &usa.territories[..] else {
            panic!("{:?}", usa.territories);
        };
        assert_eq!(capital.liberates_to, Some(Id::from("kingdom_usa")));
        assert_eq!(capital.armies.len(), 2);
        assert_eq!(hawaii.liberates_to, None);
        assert_eq!(usa.shop.armies, [(Id::from("mg_usa_army_infantry"), 25)]);
        assert_eq!(usa.shop.divisions, [(Id::from("usa_division_air"), 100)]);
        assert_eq!(c.teams[0].kingdoms, [Id::from("kingdom_usa")]);
    }

    #[test]
    fn territories_are_read_with_their_kind_links_and_slots() {
        let text = "[MGMap]\n{\n\tids = worldmap\n\twidth = 144\n\theight = 72\n\
                    \t[Territory]\n\t{\n\t\tids = Japan\n\t\ttype = NORMAL\n\
                    \t\tlocation = 96.5,41.5\n\t\tproduction = 12\n\
                    \t\t[Link]\n\t\tterritory_ids = Manchuria\n\
                    \t\trmc_attacker_ids = kingdom_attacker_1\n\
                    \t\t[ActorSlot]\n\t\tlocation = 1,2\n\t}\n\
                    \t[Territory]\n\t{\n\t\tids = Japan2\n\t\ttype = ALIAS\n\
                    \t\t[Link]\n\t\tterritory_ids = Japan\n\t}\n\
                    \t[Territory]\n\t{\n\t\tids = Sea\n\t\ttype = NEUTRAL\n\t}\n}\n";
        let maps: Vec<MetaGameMap> = read(text, "MGMap")
            .into_iter()
            .filter_map(|m| world_map(m, &strings()))
            .collect();
        let map = &maps[0];
        assert_eq!(map.size, [144.0, 72.0]);
        let kinds: Vec<TerritoryKind> = map.territories.iter().map(|t| t.kind).collect();
        use TerritoryKind::*;
        assert_eq!(kinds, [Normal, Alias, Neutral]);
        let japan = &map.territories[0];
        assert_eq!((japan.location, japan.production), ([96.5, 41.5], 12));
        assert_eq!(japan.links[0].territory, Id::from("manchuria"));
        assert_eq!(
            japan.links[0].attacker_slot,
            Some(Id::from("kingdom_attacker_1"))
        );
        assert_eq!(japan.slots, [[1.0, 2.0]]);
        assert_eq!(map.territories[1].links[0].territory, Id::from("Japan"));
    }

    #[test]
    fn divisions_are_read_with_their_prerequisites() {
        let text = "[MGDivision]\n{\n\tids = usa_division_armor\n\tname = \"Armor\"\n\
                    \ticon = divisions/USA/Armor.tga\n\tdamage = 0\n\
                    \t[DivisionPreReq]\n\tids = usa_division_infantry\n\
                    \t[DivisionPreReq]\n\tids = usa_division_mobile\n}\n";
        let divisions: Vec<MgDivision> = read(text, "MGDivision")
            .into_iter()
            .filter_map(|d| division(d, &strings()))
            .collect();
        let armor = &divisions[0];
        assert_eq!(
            armor.icon.as_deref(),
            Some("MetaGame/divisions/USA/Armor.tga")
        );
        assert_eq!(
            armor.prerequisites,
            [
                Id::from("usa_division_infantry"),
                Id::from("usa_division_mobile")
            ]
        );
    }

    #[test]
    fn destroy_behaviours_are_named_in_any_case() {
        assert_eq!(
            Destroy::named(Some("Least_Expensive")),
            Destroy::LeastExpensive
        );
        assert_eq!(Destroy::named(Some("all")), Destroy::All);
        assert_eq!(Destroy::named(None), Destroy::None);
    }
}
