//! The settings a computer player weighs each side's strength round the
//! map by.

use crate::GameData;

/// How far a thing's strength is felt, by their `SVars` names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapAnalysisRules {
    /// `DynamicMapAnalysisSpeedCap`: the fastest speed a unit's strength
    /// is spread at.
    pub speed_cap: f32,
    /// `settlement_cv_range_fudge_factor`: how many times its range a
    /// building's strength is weighed as reaching, so that it's still
    /// strong at the edge of its range.
    pub range_fudge_factor: f32,
    /// `min_cv_propogation_factor`: the share of a thing's strength left
    /// at the edge of its reach, before the exponent.
    pub influence_edge: f32,
}

impl Default for MapAnalysisRules {
    fn default() -> Self {
        MapAnalysisRules {
            speed_cap: 10.0,
            range_fudge_factor: 1.7,
            influence_edge: 0.2,
        }
    }
}

impl GameData {
    pub fn map_analysis_rules(&self) -> MapAnalysisRules {
        let d = MapAnalysisRules::default();
        MapAnalysisRules {
            speed_cap: self.svar_or(|v| v.dynamic_map_analysis_speed_cap, d.speed_cap),
            range_fudge_factor: self
                .svar_or(|v| v.settlement_cv_range_fudge_factor, d.range_fudge_factor),
            influence_edge: self.svar_or(|v| v.min_cv_propogation_factor, d.influence_edge),
        }
    }
}
