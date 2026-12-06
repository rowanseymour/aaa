//! Special operations as a side's panel shows them, and the rules for the
//! experience that pays for them.

use std::collections::HashMap;

use crate::audio::cues;
use crate::effects::vfx_cues;
use crate::is;
use crate::properties::{Pace, fill, line, number};
use crate::strings::localized;
use crate::{Cue, VfxCue};
use crate::{GameData, Id, defs};

/// A special operation as its button and tooltip show it.
#[derive(Debug, Clone, PartialEq)]
pub struct SpecialOperation {
    pub name: String,
    pub description: Option<String>,
    /// Archive path of its icon, where the archives have it.
    pub icon: Option<String>,
    /// Seconds after use before it's ready again.
    pub recharge: f32,
    /// It's used on its user's own side as soon as it's pressed, with no
    /// aiming.
    pub on_self: bool,
    /// What marks where it's aimed while it's being aimed, for one with an
    /// area.
    pub marker: Option<Marker>,
    /// The game's word for the size of the area it lands on, if it has one.
    pub area: Option<String>,
    /// What its effects do, a line each, with the lines of what an
    /// enchantment gives indented under it.
    pub effects: Vec<EffectLine>,
    /// The name of what it summons, for one that does.
    pub summons: Option<String>,
}

/// The marker of an operation with an area that doesn't name its own, as
/// the special operations' template gives them.
const CROSSHAIR: &str = "crosshair_decal_vfx";

/// A ground decal under the cursor showing the area an operation would
/// land on.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub vfx: Id,
    /// World units across, in place of the decal's own size.
    pub size: f32,
}

/// What plays as a special operation is used, on the ground at its centre.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OperationCues {
    pub sounds: Vec<Cue>,
    pub visuals: Vec<VfxCue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EffectLine {
    pub text: String,
    /// It's one of the lines under an enchantment's.
    pub indented: bool,
}

/// How a side's experience starts and grows, none at all where the data
/// doesn't say.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ExperienceRules {
    /// What every side with a faction starts a match with.
    pub starting: f32,
    /// What every side with a faction gains a second.
    pub per_second: f32,
}

/// What the tooltips need to put an operation's effects into words.
struct Words<'a> {
    strings: &'a crate::Strings,
    paces: &'a [Pace],
    properties: &'a HashMap<Id, defs::Property>,
    /// The names of templates and of thing categories, by id.
    things: &'a HashMap<Id, String>,
    categories: &'a HashMap<Id, String>,
}

impl Words<'_> {
    fn said(&self, key: &str) -> Option<&str> {
        self.strings.get(key).map(String::as_str)
    }

    /// The lines an effect gives, none for one hidden from tooltips or
    /// of a kind the game has no words for.
    fn effect(&self, e: &defs::Effect) -> Vec<EffectLine> {
        if e.hide_from_tooltip {
            return Vec::new();
        }
        let amount = number(e.amount.unwrap_or(0.0));
        let kind = |k: &str| is(&e.kind, k);
        let main = if kind("MAIN_DAMAGE") {
            self.said("ability_effect_desc_main_damage_glyph_long|cf")
                .map(|f| fill(f, &[&amount]))
        } else if kind("ADD_DAMAGE") {
            self.said("ability_effect_desc_add_damage_glyph_long|cf")
                .map(|f| fill(f, &[&amount]))
        } else if kind("MORALE_GAIN") {
            self.said("ability_effect_desc_morale_gain|f")
                .map(|f| fill(f, &[&amount]))
        } else if kind("MORALE_LOSS") {
            self.said("ability_effect_desc_morale_loss|f")
                .map(|f| fill(f, &[&amount]))
        } else if kind("HEAL") {
            let key = match is(&e.heal_type, "REPAIR") {
                true => "ability_effect_desc_repair|f",
                false => "ability_effect_desc_heal|f",
            };
            self.said(key).map(|f| fill(f, &[&amount]))
        } else if kind("SUMMON") {
            let thing = e.object_ids.as_ref().and_then(|t| self.things.get(t));
            (self.said("ability_effect_desc_summon|s").zip(thing)).map(|(f, t)| fill(f, &[t]))
        } else if kind("DESCRIBE_ECONOMY") {
            self.said("ability_effect_desc_describe_economy")
                .map(str::to_string)
        } else if kind("ENCHANTMENT") {
            let mut lines = self.enchantment(e);
            if let Some(first) = lines.first_mut() {
                first.text = self.with_versus(std::mem::take(&mut first.text), e);
            }
            return lines;
        } else {
            None
        };
        let Some(text) = main else {
            return Vec::new();
        };
        vec![EffectLine {
            text: self.with_versus(text, e),
            indented: false,
        }]
    }

    /// An effect's line, with "vs" and its targets after it where it has
    /// its own.
    fn with_versus(&self, text: String, e: &defs::Effect) -> String {
        match self.versus(e.targets.as_deref()) {
            Some(vs) => format!("{text} {vs}"),
            None => text,
        }
    }

    /// "Resupply for 30 Seconds" and the lines of what the property does.
    fn enchantment(&self, e: &defs::Effect) -> Vec<EffectLine> {
        let Some(p) = &e.enchantment_property else {
            return Vec::new();
        };
        let shared = p.ids.as_ref().and_then(|id| self.properties.get(id));
        let name = (p.name.as_deref())
            .or_else(|| shared?.name.as_deref())
            .and_then(|n| localized(self.strings, Some(n)))
            .unwrap_or_default();
        let seconds = crate::supply::duration(p, self.properties);
        let Some(format) = self.said("ability_effect_desc_enchantment|sf") else {
            return Vec::new();
        };
        let modifiers = crate::supply::modifiers(p, self.properties);
        let title = EffectLine {
            text: fill(format, &[&name, &number(seconds)]),
            indented: false,
        };
        let under = (modifiers.iter())
            .filter_map(|m| line(self.strings, self.paces, m))
            .map(|text| EffectLine {
                text,
                indented: true,
            });
        std::iter::once(title).chain(under).collect()
    }

    /// "vs Building" for an effect with targets of its own: the required
    /// ones, then "Not" and the excluded ones.
    fn versus(&self, targets: Option<&str>) -> Option<String> {
        let targets = targets.and_then(crate::named)?;
        let word = |t: &str| {
            let name = self.categories.get(&Id::from(t)).cloned();
            name.unwrap_or_else(|| t.to_string())
        };
        let targets = crate::Targets::parse(targets);
        let required: Vec<String> = targets.required.iter().map(|t| word(t.as_str())).collect();
        let excluded: Vec<String> = targets.excluded.iter().map(|t| word(t.as_str())).collect();
        let mut words = Vec::new();
        let prefix = |key| self.said(key).filter(|p| !p.is_empty());
        words.extend(prefix("ability_effect_desc_target_prefix_required"));
        words.extend(required.iter().map(String::as_str));
        if !excluded.is_empty() {
            words.extend(prefix("ability_effect_desc_target_prefix_excluded"));
            words.extend(excluded.iter().map(String::as_str));
        }
        let format = self.said("ability_effect_desc_vs_targets|s")?;
        Some(fill(format, &[&words.join(" ")]))
    }
}

/// The game's word for how far an effect reaches: its volley's spread where
/// that's wider than its area, else its area; none for one that reaches
/// nothing beyond its target.
pub(crate) fn area_word(
    strings: &crate::Strings,
    descriptions: &[defs::Description],
    area: f32,
    volley_area: f32,
) -> Option<String> {
    let (category, radius) = match volley_area > area {
        true => ("AREA_VOLLEY", volley_area),
        false => ("AREA", area),
    };
    (radius > 0.0)
        .then(|| word_for(strings, descriptions, category, radius))
        .flatten()
}

/// The game's word for a figure of `category`, such as an area's radius,
/// from its descriptions: the first range to hold it, its upper end left out.
pub(crate) fn word_for(
    strings: &crate::Strings,
    descriptions: &[defs::Description],
    category: &str,
    radius: f32,
) -> Option<String> {
    let d = (descriptions.iter()).find(|d| {
        let holds = d.range.is_some_and(|[lo, hi]| (lo..hi).contains(&radius));
        is(&d.category, category) && holds
    })?;
    localized(strings, d.description.as_deref())
}

impl GameData {
    /// Every special operation defined on its own, by id.
    pub fn special_operations(&self) -> HashMap<Id, SpecialOperation> {
        let strings = self.strings();
        let paces = self.paces(&strings);
        let definitions = self.definitions();
        let things: HashMap<Id, String> = (definitions.things.iter())
            .filter_map(|t| Some((t.id.clone(), localized(&strings, t.thing.name.as_deref())?)))
            .collect();
        let read: Vec<defs::ThingCategory> =
            self.read_all(|n| n.ends_with("thing_categories.tgi"), "ThingCategory");
        let categories: HashMap<Id, String> = (read.into_iter())
            .filter_map(|c| Some((c.ids?, localized(&strings, c.name.as_deref())?)))
            .collect();
        let words = Words {
            strings: &strings,
            paces: &paces,
            properties: &definitions.properties,
            things: &things,
            categories: &categories,
        };
        let mut out: HashMap<Id, SpecialOperation> = (definitions.abilities.iter())
            .map(|(id, a)| (id.clone(), operation(&words, &definitions.descriptions, a)))
            .collect();
        for op in out.values_mut() {
            op.icon = op.icon.take().and_then(|path| self.wide_icon(&path));
        }
        out
    }

    /// Each special operation's seconds after use before it's ready again,
    /// by id: the part of [`GameData::special_operations`] play needs,
    /// without putting the rest into words.
    pub fn operation_recharges(&self) -> HashMap<Id, f32> {
        (self.definitions().abilities.iter())
            .map(|(id, a)| (id.clone(), a.recharge_time))
            .collect()
    }

    /// What each special operation puts down first wherever it's used, by
    /// id, for those that do: what it summons hidden from its tooltip,
    /// such as smoke marking where a crate will land.
    pub fn operation_markers(&self) -> HashMap<Id, Vec<Id>> {
        (self.definitions().abilities.iter())
            .filter_map(|(id, a)| {
                let hidden = (a.effect.iter())
                    .filter(|e| crate::is(&e.kind, "SUMMON") && e.hide_from_tooltip);
                let markers: Vec<Id> = hidden.filter_map(|e| e.object_ids.clone()).collect();
                (!markers.is_empty()).then(|| (id.clone(), markers))
            })
            .collect()
    }

    /// What plays as each special operation is used, by id.
    pub fn operation_cues(&self) -> HashMap<Id, OperationCues> {
        (self.definitions().abilities.iter())
            .map(|(id, a)| {
                let cues = OperationCues {
                    sounds: cues(&a.when_do),
                    visuals: vfx_cues(&a.when_do),
                };
                (id.clone(), cues)
            })
            .collect()
    }

    /// The effects each property shows on what gains it, by id: those of
    /// the shared ones and of those special operations give.
    pub fn property_cues(&self) -> HashMap<Id, Vec<VfxCue>> {
        let definitions = self.definitions();
        let given = (definitions.abilities.iter())
            .flat_map(|(_, a)| &a.effect)
            .filter_map(|e| e.enchantment_property.as_ref());
        (definitions.properties.values().chain(given))
            .filter_map(|p| Some((p.ids.clone()?, vfx_cues(&p.when_added))))
            .filter(|(_, cues)| !cues.is_empty())
            .collect()
    }

    /// How a side's experience starts and grows: the match's Starting
    /// Experience setting and the tuning's gain a second.
    pub fn experience_rules(&self) -> ExperienceRules {
        let starting = (self.world_rule(crate::STARTING_EXPERIENCE))
            .and_then(|r| r.default?.trim().parse().ok());
        let default = ExperienceRules::default();
        ExperienceRules {
            starting: starting.unwrap_or(default.starting),
            per_second: self.svar_or(|s| s.experience_faction_gain_periodic, default.per_second),
        }
    }
}

fn operation(
    words: &Words,
    descriptions: &[defs::Description],
    a: &defs::AbilityDefinition,
) -> SpecialOperation {
    let id = a.ids.as_ref().map_or("", Id::as_str);
    let name = localized(words.strings, a.name.as_deref()).unwrap_or_else(|| id.to_string());
    let icon = (a.icon.as_deref())
        .and_then(|i| i.split_whitespace().next())
        .and_then(crate::named)
        .map(|i| i.trim_start_matches('/').to_string());
    let area = area_word(words.strings, descriptions, a.area, a.volley_area);
    SpecialOperation {
        name,
        description: localized(words.strings, a.description.as_deref()),
        icon,
        recharge: a.recharge_time,
        on_self: crate::Targets::of(a.targets.as_deref())
            .required
            .contains(&Id::from("self")),
        marker: (a.area > 0.0).then(|| Marker {
            vfx: (a.target_location_vfx.clone()).unwrap_or_else(|| Id::from(CROSSHAIR)),
            size: 2.0 * a.area,
        }),
        area,
        effects: a.effect.iter().flat_map(|e| words.effect(e)).collect(),
        summons: (a.effect.iter())
            .filter(|e| is(&e.kind, "SUMMON") && !e.hide_from_tooltip)
            .find_map(|e| words.things.get(e.object_ids.as_ref()?).cloned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings() -> crate::Strings {
        [
            ("ability_effect_desc_enchantment|sf", "%s for %g Seconds"),
            ("ability_effect_desc_summon|s", "Summons %s"),
            (
                "ability_effect_desc_add_damage_glyph_long|cf",
                "%lc+%g Extra Damage",
            ),
            ("ability_effect_desc_vs_targets|s", "vs %s"),
            ("ability_effect_desc_target_prefix_required", ""),
            ("ability_effect_desc_target_prefix_excluded", "Not"),
            ("modifier_desc_flag_supplied", "Supplied"),
            (
                "modifier_desc_multiply_resupply_rate|f",
                "%+g%% to Resupply Rate",
            ),
            ("descriptions_area_large", "Large"),
            ("resupply_name", "Resupply"),
            ("op_name", "Armored Resupply"),
            (
                "op_description",
                "Provides supply to target armor regiments.",
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    fn definition(text: &str) -> defs::AbilityDefinition {
        crate::tests::read(text, "AbilityDefinition")
    }

    fn shown(a: &defs::AbilityDefinition) -> SpecialOperation {
        let strings = strings();
        let categories = HashMap::from([(Id::from("building"), "Building".to_string())]);
        let things = HashMap::from([(Id::from("crate"), "Supply Crate".to_string())]);
        let words = Words {
            strings: &strings,
            paces: &[],
            properties: &HashMap::new(),
            things: &things,
            categories: &categories,
        };
        let descriptions = [defs::Description {
            category: Some("AREA".into()),
            description: Some("#descriptions_area_large".into()),
            range: Some([4.0, 1000.0]),
        }];
        operation(&words, &descriptions, a)
    }

    #[test]
    fn operations_on_their_own_side_need_no_aiming() {
        let scan = definition(
            "[AbilityDefinition]\n{\n\tIDS = radar_scan\n\ttargets = +ACTOR, +SELF, +INVULNERABLE\n}\n",
        );
        let drop = definition("[AbilityDefinition]\n{\n\tIDS = supply_drop\n\ttargets = NULL\n}\n");
        assert_eq!((shown(&scan).on_self, shown(&drop).on_self), (true, false));
    }

    #[test]
    fn only_operations_with_an_area_are_marked_while_aimed_across_it() {
        let marked = |text: &str| shown(&definition(text)).marker;
        let area = "[AbilityDefinition]\n{\n\tIDS = fear\n\tarea = 15\n\ttarget_location_vfx = crosshair\n}\n";
        let volley = "[AbilityDefinition]\n{\n\tIDS = drop\n\tvolley_area = 5\n\ttarget_location_vfx = crosshair\n\t[Flags]\n\ttarget_location = true\n}\n";
        let marker = Marker {
            vfx: Id::from("crosshair"),
            size: 30.0,
        };
        assert_eq!(marked(area), Some(marker));
        assert_eq!(marked(volley), None);
        // One that names none has the crosshair.
        let unnamed = "[AbilityDefinition]\n{\n\tIDS = bomb\n\tarea = 2\n}\n";
        let crosshair = Some(Id::from(CROSSHAIR));
        assert_eq!(marked(unnamed).map(|m| m.vfx), crosshair);
    }

    #[test]
    fn an_operation_giving_no_minimap_fog_reveals_for_its_property_s_time() {
        let scan = definition(
            "[AbilityDefinition]\n{\n\tIDS = radar_scan\n\t[Effect]\n\t{\n\t\ttype = ENCHANTMENT\n\
             \t\t[EnchantmentProperty]\n\t\t{\n\t\t\tIDS = scanned\n\t\t\tduration = 10\n\
             \t\t\t[Modifier]\n\t\t\t{\n\t\t\t\ttype = FLAG\n\t\t\t\tmodifier_flag = MINIMAP_NO_FOG\n\t\t\t}\n\t\t}\n\t}\n}\n",
        );
        assert_eq!(crate::supply::reveals(&scan, &HashMap::new()), Some(10.0));
        let other = definition("[AbilityDefinition]\n{\n\tIDS = fear\n}\n");
        assert_eq!(crate::supply::reveals(&other, &HashMap::new()), None);
    }

    #[test]
    fn a_reveal_falls_back_to_its_shared_property_s_flag_and_time() {
        let text = "[Property]\n{\n\tIDS = scanned\n\tduration = 12\n\
                    \t[Modifier]\n\t{\n\t\ttype = FLAG\n\t\tmodifier_flag = MINIMAP_NO_FOG\n\t}\n}\n";
        let shared: defs::Property = crate::tests::read(text, "Property");
        let properties = HashMap::from([(Id::from("scanned"), shared)]);
        let scan = definition(
            "[AbilityDefinition]\n{\n\tIDS = radar_scan\n\t[Effect]\n\t{\n\t\ttype = ENCHANTMENT\n\
             \t\t[EnchantmentProperty]\n\t\t{\n\t\t\tIDS = scanned\n\t\t}\n\t}\n}\n",
        );
        assert_eq!(crate::supply::reveals(&scan, &properties), Some(12.0));
    }

    #[test]
    fn enchantments_say_what_they_give_and_for_how_long() {
        let a = definition(
            "[AbilityDefinition]\n{\n\tIDS = resupply_tank\n\tname = \"#op_name\"\n\
             \tdescription = \"#op_description\"\n\ticon = /UI/%s/Game/SpecialOps/IconResupply.png\n\
             \trecharge_time = 300\n\tarea = 15\n\
             \t[Effect]\n\t{\n\t\ttype = ENCHANTMENT\n\t\t[EnchantmentProperty]\n\t\t{\n\
             \t\t\tIDS = resupply\n\t\t\tname = \"#resupply_name\"\n\t\t\tduration = 30\n\
             \t\t\t[Modifier]\n\t\t\t{\n\t\t\t\ttype = FLAG\n\t\t\t\tmodifier_flag = SUPPLIED\n\t\t\t}\n\
             \t\t\t[Modifier]\n\t\t\t{\n\t\t\t\ttype = MULTIPLY\n\t\t\t\tattribute = RESUPPLY_RATE\n\
             \t\t\t\tamount = 0.25\n\t\t\t}\n\t\t}\n\t}\n}\n",
        );
        let op = shown(&a);
        assert_eq!(op.name, "Armored Resupply");
        assert_eq!(
            op.icon.as_deref(),
            // Found in the archives by `special_operations`.
            Some("UI/%s/Game/SpecialOps/IconResupply.png")
        );
        assert_eq!((op.recharge, op.area.as_deref()), (300.0, Some("Large")));
        let lines: Vec<(&str, bool)> = (op.effects.iter())
            .map(|l| (l.text.as_str(), l.indented))
            .collect();
        assert_eq!(
            lines,
            [
                ("Resupply for 30 Seconds", false),
                ("Supplied", true),
                ("+25% to Resupply Rate", true)
            ]
        );
    }

    #[test]
    fn hidden_effects_say_nothing_and_targets_follow_vs() {
        let a = definition(
            "[AbilityDefinition]\n{\n\tIDS = bomb\n\
             \t[Effect]\n\t{\n\t\ttype = SUMMON\n\t\tobject_ids = crate\n\t\thide_from_tooltip = true\n\t}\n\
             \t[Effect]\n\t{\n\t\ttype = SUMMON\n\t\tobject_ids = crate\n\t}\n\
             \t[Effect]\n\t{\n\t\ttype = ADD_DAMAGE\n\t\tamount = 900\n\t\ttargets = building, -friend\n\t}\n}\n",
        );
        let op = shown(&a);
        let lines: Vec<&str> = op.effects.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            lines,
            [
                "Summons Supply Crate",
                "+900 Extra Damage vs Building Not friend"
            ]
        );
        // No name of its own, and no area to name.
        assert_eq!((op.name.as_str(), op.area), ("bomb", None));
    }

    #[test]
    fn enchantments_with_targets_of_their_own_say_so() {
        let a = definition(
            "[AbilityDefinition]\n{\n\tIDS = sandbag\n\
             \t[Effect]\n\t{\n\t\ttype = ENCHANTMENT\n\t\ttargets = building\n\
             \t\t[EnchantmentProperty]\n\t\t{\n\t\t\tname = \"#resupply_name\"\n\
             \t\t\tduration = 30\n\t\t}\n\t}\n}\n",
        );
        let op = shown(&a);
        let lines: Vec<&str> = op.effects.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(lines, ["Resupply for 30 Seconds vs Building"]);
    }

    #[test]
    fn formats_fill_in_order() {
        assert_eq!(
            fill("Recharging (%d:%.2d left)", &["4", "05"]),
            "Recharging (4:05 left)"
        );
        assert_eq!(fill("%lc%g Damage", &["20"]), "20 Damage");
    }
}
