//! What machines compare of each other's installs before one joins
//! another's game: see the multiplayer spec's joining checks.

use serde::{Deserialize, Serialize};

use crate::{Added, GameData};

/// One machine's install, as a host and a joiner compare it. Sources and
/// mods compare without regard to case, so they're kept lower-case.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Install {
    /// The release, and which game it is.
    pub version: String,
    pub game: String,
    /// The counted data sources in the order added, each as written in
    /// `startup/autoexec.txt` with an archive's release number, or 0 for
    /// a folder.
    pub sources: Vec<(String, u32)>,
    /// Each mod's name in the order added, empty for a folder.
    pub mods: Vec<String>,
    /// The sum over the definition files loaded.
    pub data: u64,
}

/// The kinds of definition whose files the data sum takes in.
const COUNTED: &[&str] = &[
    "Thing",
    "Unit",
    "Projectile",
    "VFX",
    "TriggerElement",
    "TargetType",
    "AbilityType",
    "EnchantmentType",
    "DamageType",
    "Nation",
    "Faction",
    "WorldRule",
    "Resource",
    "TeamCommand",
    "ActorCommand",
    "ActorState",
    "Handicap",
    "Property",
    "AbilityDefinition",
    "SettlementLayout",
    "OrganizationLayout",
    "Formation",
    "GroupFormation",
    "Terrain",
    "DenizenType",
    "NameList",
];

/// What a file adds to the data sum: the character codes of each of its
/// lines, without trailing whitespace.
fn file_sum(text: &str) -> u64 {
    (text.lines())
        .map(|line| line.trim_end_matches(|c: char| c.is_ascii_whitespace()))
        .flat_map(str::chars)
        .map(u64::from)
        .sum()
}

impl GameData {
    /// This machine's install, as a game it joins or hosts compares it.
    pub fn install(&self) -> Install {
        (*self.kept("install", || self.read_install())).clone()
    }

    /// The language the install is in, as its data names it.
    pub fn language(&self) -> String {
        self.avar(|v| v.language_ids.clone()).unwrap_or_default()
    }

    fn read_install(&self) -> Install {
        let var = |of: fn(&crate::defs::AVars) -> Option<String>| self.avar(of).unwrap_or_default();
        let sources = (self.sources.iter())
            .filter(|s| matches!(s.added, Added::Depot | Added::Mod) && s.priority == 0)
            .map(|s| (s.written.to_lowercase(), s.release))
            .collect();
        let mods = (self.sources.iter())
            .filter(|s| s.added == Added::Mod)
            .map(|s| s.mod_name.to_lowercase())
            .collect();
        Install {
            version: var(|v| v.version.clone()),
            game: var(|v| v.application_ids.clone()),
            sources,
            mods,
            data: self.data_sum(),
        }
    }

    fn data_sum(&self) -> u64 {
        let counted = |block: &tgi::Block| {
            (block.kind()).is_some_and(|k| COUNTED.iter().any(|c| c.eq_ignore_ascii_case(k)))
        };
        (self.tgis.iter())
            .filter(|name| {
                self.parsed(name)
                    .is_some_and(|p| p.root.blocks().any(counted))
            })
            .filter_map(|name| self.read(name))
            .map(|bytes| file_sum(&tgi::decode(&bytes)))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_sums_its_lines_without_breaks_or_trailing_whitespace() {
        assert_eq!(file_sum("ab \t\r\n\r\n c"), 97 + 98 + 32 + 99);
        // Swapping characters keeps the sum.
        assert_eq!(file_sum("x = 150"), file_sum("x = 105"));
    }
}
