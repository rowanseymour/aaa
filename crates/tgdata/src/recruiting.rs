//! What recruiters list and what each listing needs, costs and takes to
//! arrive.

use std::collections::HashMap;
use std::sync::Arc;

use crate::{
    Amounts, GameData, Id, Layout, ResourceKind, add_renames, defs, icon_beside, renamed, renames,
    strings::localized, ui_path,
};

/// How a template shows on the button that commissions or recruits it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    pub name: String,
    /// What the object display says of it.
    pub description: Option<String>,
    /// Archive path of its button's icon.
    pub icon: Option<String>,
    /// Archive path of the icon its defence shows by.
    pub defense_icon: Option<String>,
    /// What it costs, earns and takes to keep, by resource.
    pub cost: Vec<Amount>,
    pub production: Vec<Amount>,
    pub upkeep: Vec<Amount>,
}

/// So much of a resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Amount {
    /// The resource's id, such as `money`.
    pub kind: Id,
    /// Its localized name, such as Money.
    pub resource: String,
    pub amount: f32,
}

/// The aircraft that flies a template to where it's recruited.
#[derive(Debug, Clone, PartialEq)]
pub struct Airlift {
    /// The aircraft's template.
    pub transport: Id,
    /// World units a second it flies at.
    pub speed: f32,
    /// The radius of the circle it turns in.
    pub turn_radius: f32,
    /// How far above the ground it flies.
    pub height: f32,
    /// How far above the ground it comes to rest when it comes down.
    pub taxi_height: f32,
    /// Seconds between the things it drops.
    pub delay: f32,
}

/// The boat that carries a template ashore.
#[derive(Debug, Clone, PartialEq)]
pub struct Sealift {
    /// The boat's template.
    pub transport: Id,
    /// Seconds between the things it puts out.
    pub delay: f32,
    /// Where, from the boat, what it carries is made and walks to.
    pub deploy: DeployPoints,
}

/// How a template falls when it's dropped from the air.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fall {
    /// How far below what drops it it starts.
    pub height: f32,
    /// How much nearer it lands to where it's dropped than its fall alone
    /// would carry it.
    pub drag: f32,
}

/// How a template packs and unpacks.
#[derive(Debug, Clone, PartialEq)]
pub struct Deployment {
    /// For a packed building, such as a supply truck, the template it
    /// unpacks into.
    pub unpacks_into: Option<Id>,
    /// For a packed building, where it stands from the building it unpacks
    /// into, and the way it faces when the building packs into it, in world
    /// space whichever way the building faces.
    pub packed_offset: [f32; 2],
    pub packed_facing: [f32; 2],
    /// For a building, the seconds packing and unpacking take.
    pub packing: f32,
    pub unpacking: f32,
    /// For a building, the share of its health at or below which it can't
    /// pack.
    pub pack_health_min: f32,
}

impl Deployment {
    /// What a template's deployment leaves out, or one without a deployment.
    pub const DEFAULT: Deployment = Deployment {
        unpacks_into: None,
        packed_offset: [0.0, 0.0],
        packed_facing: [0.0, -1.0],
        packing: 7.0,
        unpacking: 7.0,
        pack_health_min: 0.5,
    };
}

impl Default for Deployment {
    fn default() -> Self {
        Deployment::DEFAULT
    }
}

/// What recruiting a template needs: buildings the player has standing,
/// and properties the recruiter or its side has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Requires {
    /// Each building, by every id that meets the need for it: its current
    /// one first, then any it was renamed from and what it upgrades into.
    pub structures: Vec<Vec<Id>>,
    /// Every one of them, the recruiter's own or, for a technology, its
    /// side's.
    pub properties: Vec<Id>,
    /// Whether a recruiter missing one of `properties` leaves it out of
    /// its menu, rather than greying it.
    pub hide: bool,
}

/// A property a side can hold, as its research button shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Technology {
    pub name: String,
    pub description: Option<String>,
    /// Archive path of its button's icon.
    pub icon: Option<String>,
    /// What it says under its name: who it's for, then a line for each
    /// thing it does that the game has words for.
    pub lines: Vec<String>,
}

/// Where what a building recruits appears and goes, from where it stands:
/// x across its facing and y along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeployPoints {
    pub creation: [f32; 2],
    pub deployment: [f32; 2],
}

/// Every structure id that meets a need for `structure`: each id it goes
/// by (see [`GameData::structure_aliases`]), its own first, then those of
/// what it upgrades into, however many times over.
pub(crate) fn meeting(
    structure: &Id,
    aliases: impl Fn(&Id) -> Vec<Id>,
    upgrades: &HashMap<Id, Vec<Id>>,
) -> Vec<Id> {
    let mut out: Vec<Id> = Vec::new();
    let mut todo = vec![structure.clone()];
    while let Some(s) = todo.pop() {
        for id in aliases(&s) {
            if !out.contains(&id) {
                todo.extend(upgrades.get(&id).into_iter().flatten().cloned());
                out.push(id);
            }
        }
    }
    out
}

impl GameData {
    /// What each template that recruits lists, in the order its buttons
    /// take, by template id: for a Corps HQ, what it commissions.
    pub fn recruit_lists(&self) -> HashMap<Id, Vec<Id>> {
        self.by_template(|t| {
            let list = &t.recruit_component.as_ref()?.recruit_actor;
            let ids: Vec<Id> = list.iter().filter_map(|r| r.actor_ids.clone()).collect();
            (!ids.is_empty()).then_some(ids)
        })
    }

    /// How each template that packs or unpacks does, by template id.
    pub fn deployments(&self) -> HashMap<Id, Deployment> {
        self.by_template(|t| {
            let m = t.mobile_deployment_component.as_ref()?;
            let d = Deployment::DEFAULT;
            Some(Deployment {
                unpacks_into: crate::not_null(m.unpack_to_actor_ids.clone()),
                packed_offset: m.packed_position_offset.unwrap_or(d.packed_offset),
                packed_facing: m.packed_orientation.unwrap_or(d.packed_facing),
                packing: m.packing_length.unwrap_or(d.packing),
                unpacking: m.unpacking_length.unwrap_or(d.unpacking),
                pack_health_min: m.pack_health_min.unwrap_or(d.pack_health_min),
            })
        })
    }

    /// The packed building, such as a truck, that each building packs into,
    /// by template id: of those that unpack into it, the one defined first.
    pub fn packs_into(&self) -> HashMap<Id, Id> {
        let renames = self.thing_renames();
        let mut out = HashMap::new();
        for t in &self.definitions().things {
            let into = crate::not_null(
                (t.thing.mobile_deployment_component.as_ref())
                    .and_then(|m| m.unpack_to_actor_ids.clone()),
            );
            if let Some(into) = into {
                let into = renamed(&renames, &into);
                out.entry(into).or_insert_with(|| t.id.clone());
            }
        }
        add_renames(&mut out, &self.translations(), "Thing");
        out
    }

    /// Seconds recruiting or commissioning one of each template takes, by
    /// template id: an organization's recruit time, else the inverse of
    /// how fast it resupplies.
    pub fn recruit_times(&self) -> HashMap<Id, f32> {
        self.by_template(|t| match &t.organization_component {
            Some(o) => o.recruit_time,
            None => {
                let rate = t.element_component.as_ref()?.resupply_rate?;
                // The game takes half a tick for what never resupplies.
                Some(if rate > 0.0 { 1.0 / rate } else { 0.05 })
            }
        })
    }

    /// The templates that can be recruited (`recruitable = YES`), in the
    /// order the data defines them.
    pub fn recruitables(&self) -> Vec<Id> {
        let renames = self.thing_renames();
        (self.definitions().things.iter())
            .filter(|t| crate::is(&t.thing.recruitable, "yes"))
            .map(|t| renamed(&renames, &t.id))
            .collect()
    }

    /// What buildings recruiting each template needs, by template id, for
    /// those that need any.
    pub fn requirements(&self) -> HashMap<Id, Requires> {
        let aliases = self.structure_aliases();
        let upgrades = self.upgrades();
        let meeting = |s: &Id| meeting(s, &aliases, &upgrades);
        self.by_template(|t| {
            let e = t.element_component.as_ref()?;
            let structures: Vec<Vec<Id>> = crate::listed(e.required_structures.as_deref())
                .iter()
                .map(meeting)
                .collect();
            let properties = crate::listed(e.required_properties.as_deref());
            (!structures.is_empty() || !properties.is_empty()).then_some(Requires {
                structures,
                properties,
                hide: t.hide_if_missing_properties.unwrap_or(true),
            })
        })
    }

    /// The properties a side can hold, by id.
    pub fn technologies(&self) -> Arc<HashMap<Id, Technology>> {
        self.kept("technologies", || self.read_technologies())
    }

    fn read_technologies(&self) -> HashMap<Id, Technology> {
        let strings = self.strings();
        let mut lines = self.property_lines();
        let definitions = self.definitions();
        (definitions.properties.iter())
            .filter(|(_, p)| p.is_technology)
            .map(|(id, p)| {
                let file = definitions
                    .property_files
                    .get(id)
                    .map_or("", String::as_str);
                let icon = icon_beside(file, p.action_button_icon.as_deref());
                let technology = Technology {
                    name: localized(&strings, p.name.as_deref()).unwrap_or_else(|| id.to_string()),
                    description: localized(&strings, p.description.as_deref()),
                    icon,
                    lines: lines.remove(id).unwrap_or_default(),
                };
                (id.clone(), technology)
            })
            .collect()
    }

    /// The transport each template that's carried to where it's recruited
    /// names, by template id.
    pub fn transports(&self) -> HashMap<Id, Id> {
        self.by_template(|t| crate::not_null(t.transport_actor.clone()))
    }

    /// How each template that's flown to where it's recruited gets
    /// there, by template id, its transport found by an id the game has
    /// since renamed too.
    pub fn airlifts(&self) -> HashMap<Id, Airlift> {
        let definitions = self.definitions();
        let things = definitions.by_id(&self.translations());
        let plane = |id: &Id| {
            let t = things.get(id)?;
            let mover = t.mover_component.as_ref()?;
            Some(Airlift {
                transport: id.clone(),
                speed: mover.speed_max?,
                turn_radius: mover.turn_radius.unwrap_or(0.0),
                height: t.aircraft_component.as_ref()?.operational_height?,
                taxi_height: (t.aircraft_component.as_ref())
                    .and_then(|a| a.taxi_height)
                    .unwrap_or(0.0),
                delay: (t.transport_component.as_ref())
                    .and_then(|c| c.deployment_delay)
                    .unwrap_or(0.0),
            })
        };
        (self.transports().into_iter())
            .filter_map(|(cargo, transport)| Some((cargo, plane(&transport)?)))
            .collect()
    }

    /// How each template that's carried by a transport that doesn't fly
    /// gets ashore, by template id.
    pub fn sealifts(&self) -> HashMap<Id, Sealift> {
        let definitions = self.definitions();
        let things = definitions.by_id(&self.translations());
        let points = self.deploy_points();
        let airlifts = self.airlifts();
        let boat = |id: &Id| {
            let t = things.get(id)?;
            let delay = (t.transport_component.as_ref()).and_then(|c| c.deployment_delay);
            Some(Sealift {
                transport: id.clone(),
                delay: delay.unwrap_or(0.0),
                deploy: *points.get(id)?,
            })
        };
        (self.transports().into_iter())
            .filter(|(cargo, _)| !airlifts.contains_key(cargo))
            .filter_map(|(cargo, transport)| Some((cargo, boat(&transport)?)))
            .collect()
    }

    /// How each template falls when it's dropped, by template id.
    pub fn falls(&self) -> HashMap<Id, Fall> {
        self.by_template(|t| {
            Some(Fall {
                height: t.size.iter().find_map(|s| s.height).unwrap_or(0.0),
                drag: t.fall_drag.unwrap_or(0.0),
            })
        })
    }

    /// How fast what falls gains speed, in world units a second each
    /// second.
    pub fn gravity(&self) -> Option<f32> {
        self.svar(|v| v.gravity).map(f32::abs)
    }

    /// How much of its speed times gravity an aircraft shot down gains in
    /// sinking speed each second.
    pub fn plane_fall_gravity_tweak(&self) -> Option<f32> {
        self.svar(|v| v.plane_fall_gravity_tweak)
    }

    /// Every id a building a requirement names may go by on a map, as maps
    /// may still place one under any id it once had: its current one
    /// first, then those it was renamed from.
    pub(crate) fn structure_aliases(&self) -> impl Fn(&Id) -> Vec<Id> + use<> {
        let renames = self.thing_renames();
        let mut aliases: HashMap<Id, Vec<Id>> = HashMap::new();
        for (old, new) in &renames {
            aliases.entry(new.clone()).or_default().push(old.clone());
        }
        for olds in aliases.values_mut() {
            olds.sort_unstable();
        }
        move |s: &Id| {
            let id = renamed(&renames, s);
            let olds = aliases.get(&id).cloned().unwrap_or_default();
            std::iter::once(id).chain(olds).collect()
        }
    }

    /// What each structure template can be upgraded into, by template id,
    /// for those that can.
    pub fn upgrades(&self) -> HashMap<Id, Vec<Id>> {
        self.by_template(|t| {
            let c = t.construction_component.as_ref()?;
            let ids: Vec<Id> = c.upgrade.iter().filter_map(|u| u.ids.clone()).collect();
            (!ids.is_empty()).then_some(ids)
        })
    }

    /// Each renamed object template's old id to its new one.
    fn thing_renames(&self) -> HashMap<Id, Id> {
        renames(&self.translations(), "Thing")
    }

    /// Where what each template recruits appears, by template id.
    pub fn deploy_points(&self) -> HashMap<Id, DeployPoints> {
        self.by_template(|t| {
            let d = t.denizen_component.as_ref()?.deployment_info.as_ref()?;
            let creation = d.creation_offset.unwrap_or([0.0, 0.0]);
            Some(DeployPoints {
                creation,
                deployment: d.deployment_offset.unwrap_or(creation),
            })
        })
    }

    /// How each template that has a name shows on the button that
    /// commissions or recruits it, by template id. An organization costs
    /// what its captain, the one member it's raised with, does as well as
    /// its own, which for a Division HQ is all of it, and takes to keep its
    /// own upkeep and each member's.
    pub fn listings(&self) -> Arc<HashMap<Id, Listing>> {
        self.kept("listings", || self.read_listings())
    }

    fn read_listings(&self) -> HashMap<Id, Listing> {
        let strings = self.strings();
        let resources = self.resources();
        let layouts = self.layouts();
        let definitions = self.definitions();
        // Templates may name their members by ids since renamed.
        let things = definitions.by_id(&self.translations());
        self.by_template(|t| {
            let view = t.view.as_ref();
            let captain = t
                .organization_component
                .as_ref()
                .and_then(|o| o.slot.last()?.element_ids.as_ref())
                .and_then(|id| things.get(id));
            let economies: Vec<&defs::EconomyComponent> = [Some(t), captain.copied()]
                .into_iter()
                .flatten()
                .filter_map(|t| t.economy_component.as_ref())
                .collect();
            let economy = |of: fn(&defs::EconomyComponent) -> Option<&defs::Resources>| {
                amounts(&resources, economies.iter().filter_map(|&e| of(e)))
            };
            let members = members(t, &things, &layouts);
            Some(Listing {
                name: localized(&strings, t.name.as_deref())?,
                description: localized(&strings, t.description.as_deref())
                    .filter(|d| !d.trim().is_empty()),
                defense_icon: (t.body_component.as_ref())
                    .and_then(|b| ui_path(b.defense_icon.as_deref()?)),
                icon: view
                    .and_then(|v| v.icon.as_deref())
                    .filter(|i| crate::starts_with_ignore_case(i, "/ui/"))
                    .and_then(ui_path),
                cost: economy(|e| e.cost.as_ref()),
                production: amounts(&resources, production(t, &members)),
                upkeep: amounts(&resources, upkeep(t, &members)),
            })
        })
    }
}

/// The resources given, totalled, with their names, in the order the data
/// defines the resources.
fn amounts<'a>(
    resources: &[ResourceKind],
    of: impl Iterator<Item = &'a defs::Resources>,
) -> Vec<Amount> {
    let totals = of
        .map(Amounts::from)
        .fold(Amounts::default(), |sum, a| sum + a);
    (resources.iter())
        .map(|r| (r, totals.get(r.id.as_str())))
        .filter(|&(_, amount)| amount != 0.0)
        .map(|(r, amount)| Amount {
            kind: r.id.clone(),
            resource: r.name.clone(),
            amount,
        })
        .collect()
}

/// An organization template's members when whole: each slot's, once for
/// every place its layout gives the slot in its starting formation, or
/// once where the layout isn't known.
fn members<'a>(
    t: &defs::Thing,
    things: &HashMap<Id, &'a defs::Thing>,
    layouts: &HashMap<Id, Layout>,
) -> Vec<&'a defs::Thing> {
    let Some(o) = &t.organization_component else {
        return Vec::new();
    };
    let layout = o.layout_ids.as_ref().and_then(|l| layouts.get(l));
    let places = |slot: usize| {
        let start = layout.and_then(|l| l.formations.get(l.default));
        start.and_then(|f| f.slots.get(slot)).map_or(1, Vec::len)
    };
    (o.slot.iter().enumerate())
        .filter_map(|(i, s)| Some((i, *things.get(s.element_ids.as_ref()?)?)))
        .flat_map(|(i, member)| std::iter::repeat_n(member, places(i)))
        .collect()
}

/// What a template earns as it's shown: its own `[Production]`, or for a
/// regiment the sum of its `members`'.
fn production<'a>(
    t: &'a defs::Thing,
    members: &[&'a defs::Thing],
) -> impl Iterator<Item = &'a defs::Resources> {
    let earners = if members.is_empty() {
        vec![t]
    } else {
        members.to_vec()
    };
    earners
        .into_iter()
        .filter_map(|t| t.economy_component.as_ref()?.production.as_ref())
}

/// What a template takes to keep as it's shown: its own `[Upkeep]` and,
/// for a regiment, each of its `members`'.
fn upkeep<'a>(
    t: &'a defs::Thing,
    members: &[&'a defs::Thing],
) -> impl Iterator<Item = &'a defs::Resources> {
    std::iter::once(t)
        .chain(members.iter().copied())
        .filter_map(|t| t.economy_component.as_ref()?.upkeep.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Formation;

    #[test]
    fn a_structure_is_met_by_what_it_upgrades_into_however_far_by_any_id() {
        let ids = |ids: &[&str]| ids.iter().map(|&i| Id::from(i)).collect::<Vec<_>>();
        let upgrades = HashMap::from([
            (Id::from("village"), ids(&["town"])),
            (Id::from("town"), ids(&["city"])),
            // A loop doesn't go round for ever.
            (Id::from("city"), ids(&["village"])),
        ]);
        let aliases = |s: &Id| match s.as_str() {
            "town" => ids(&["town", "old_town"]),
            _ => vec![s.clone()],
        };
        let found = meeting(&Id::from("village"), aliases, &upgrades);
        assert_eq!(found, ids(&["village", "town", "old_town", "city"]));
        // What it came from doesn't count.
        let upgrades = HashMap::from([
            (Id::from("village"), ids(&["town"])),
            (Id::from("town"), ids(&["city"])),
        ]);
        let found = meeting(&Id::from("town"), |s: &Id| vec![s.clone()], &upgrades);
        assert_eq!(found, ids(&["town", "city"]));
    }

    /// AA's resources, in its order.
    fn test_resources() -> Vec<ResourceKind> {
        vec![
            ResourceKind::stockpiled("money"),
            ResourceKind::upkeep("ammo", Amounts::default()),
            ResourceKind::upkeep("unit_limit_provided", Amounts::default()),
            ResourceKind::limited("unit_limit_consumed", "unit_limit_provided"),
        ]
    }

    fn owned(of: &[(&str, f32)]) -> Vec<(String, f32)> {
        of.iter().map(|&(k, v)| (k.to_string(), v)).collect()
    }

    #[test]
    fn production_is_the_templates_own_or_its_members() {
        let parsed = tgi::parse(
            "[Thing]\n{\n\tIDS = truck\n\t[EconomyComponent]\n\t{\n\
             \t\t[Production]\n\t\t{\n\t\t\tmoney = 12\n\t\t\tunit_limit_provided = 5\n\t\t}\n\
             \t}\n}\n\
             [Thing]\n{\n\tIDS = regiment\n\t[EconomyComponent]\n\t{\n\
             \t\t[Production]\n\t\t{\n\t\t\tmoney = 99\n\t\t}\n\t}\n\
             \t[OrganizationComponent]\n\t{\n\
             \t\t[Slot]\n\t\t{\n\t\t\telement_ids = truck\n\t\t}\n\
             \t\t[Slot]\n\t\t{\n\t\t\telement_ids = truck\n\t\t}\n\t}\n}\n",
        );
        let things: Vec<(Id, defs::Thing)> = parsed
            .root
            .blocks_of("Thing")
            .zip(["truck", "regiment"])
            .map(|(b, id)| (Id::from(id), tgi::from_block(b).unwrap()))
            .collect();
        let by_id: HashMap<Id, &defs::Thing> = things.iter().map(|(i, t)| (i.clone(), t)).collect();
        let earned = |id: &str| -> Vec<(String, f32)> {
            let t = by_id[&Id::from(id)];
            let members = members(t, &by_id, &HashMap::new());
            amounts(&test_resources(), production(t, &members))
                .into_iter()
                .map(|a| (a.kind.to_string(), a.amount))
                .collect()
        };
        assert_eq!(
            earned("truck"),
            owned(&[("money", 12.0), ("unit_limit_provided", 5.0)])
        );
        assert_eq!(
            earned("regiment"),
            owned(&[("money", 24.0), ("unit_limit_provided", 10.0)])
        );
    }

    #[test]
    fn upkeep_is_the_templates_own_and_each_members() {
        let parsed = tgi::parse(
            "[Thing]\n{\n\tIDS = man\n\t[EconomyComponent]\n\t{\n\
             \t\t[Upkeep]\n\t\t{\n\t\t\tammo = 1\n\t\t}\n\t}\n}\n\
             [Thing]\n{\n\tIDS = regiment\n\t[EconomyComponent]\n\t{\n\
             \t\t[Upkeep]\n\t\t{\n\t\t\tunit_limit_consumed = 1\n\t\t}\n\t}\n\
             \t[OrganizationComponent]\n\t{\n\t\tlayout_ids = line\n\
             \t\t[Slot]\n\t\t{\n\t\t\telement_ids = man\n\t\t}\n\
             \t\t[Slot]\n\t\t{\n\t\t\telement_ids = man\n\t\t}\n\
             \t\t[Slot]\n\t\t{\n\t\t\telement_ids = man\n\t\t}\n\t}\n}\n",
        );
        let things: Vec<(Id, defs::Thing)> = parsed
            .root
            .blocks_of("Thing")
            .zip(["man", "regiment"])
            .map(|(b, id)| (Id::from(id), tgi::from_block(b).unwrap()))
            .collect();
        let by_id: HashMap<Id, &defs::Thing> = things.iter().map(|(i, t)| (i.clone(), t)).collect();
        let regiment = by_id[&Id::from("regiment")];
        let kept = |layouts: &HashMap<Id, Layout>| -> Vec<(String, f32)> {
            let members = members(regiment, &by_id, layouts);
            amounts(&test_resources(), upkeep(regiment, &members))
                .into_iter()
                .map(|a| (a.kind.to_string(), a.amount))
                .collect()
        };
        // In the order the resources are defined, not named.
        let whole = owned(&[("ammo", 3.0), ("unit_limit_consumed", 1.0)]);
        assert_eq!(kept(&HashMap::new()), whole);
        // A slot's member counts for each place its layout gives the slot.
        let line = Layout {
            formations: vec![Formation {
                id: Id::from("column"),
                slots: vec![vec![[0.0; 2]; 3], vec![[0.0; 2]], vec![[0.0; 2]]],
                aggressive: false,
                organized: true,
                herding: false,
                effect: Default::default(),
                types: Vec::new(),
            }],
            default: 0,
            combat: None,
            retreat: None,
            primary: None,
            locked: Vec::new(),
            kinds: Vec::new(),
            broken: Default::default(),
            broken_types: Vec::new(),
        };
        assert_eq!(
            kept(&HashMap::from([(Id::from("line"), line)])),
            owned(&[("ammo", 5.0), ("unit_limit_consumed", 1.0)])
        );
    }
}
