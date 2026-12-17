//! The scoring statistics (`[Statistic]` in `Scoring/`), which the score
//! screen shows and computer players' moods are filtered by.

use serde::Deserialize;

use crate::{GameData, Id, scoped};

/// A statistic as its block holds it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct StatisticBlock {
    ids: Option<Id>,
    /// What it measures, set by the template it's made from.
    stat_type: Option<String>,
    resource_ids: Option<Id>,
}

/// What a statistic measures.
#[derive(Debug, Clone, PartialEq)]
pub enum Statistic {
    /// A count, held now or added up as play goes.
    Count,
    /// A favourite thing, with no number.
    Favorite,
    /// The total of a resource produced since play began.
    Production(Id),
    /// A resource's net amount a minute.
    Rate(Id),
    /// A weighted sum of other statistics.
    Score,
}

impl Statistic {
    fn of(block: &StatisticBlock) -> Option<Statistic> {
        let resource = || block.resource_ids.clone();
        let kind = block.stat_type.as_deref().unwrap_or("VARIABLE");
        Some(match kind.to_ascii_uppercase().as_str() {
            "VARIABLE" => Statistic::Count,
            "FAVORITE" => Statistic::Favorite,
            "PRODUCTION" => Statistic::Production(resource()?),
            "RATE" => Statistic::Rate(resource()?),
            "SCORE" => Statistic::Score,
            _ => return None,
        })
    }
}

impl GameData {
    /// The scoring statistics, by id.
    pub fn statistics(&self) -> Vec<(Id, Statistic)> {
        let mut files = self.parse_tgis(|n| {
            n.starts_with("scoring/") || n.starts_with("templates/template_scoring")
        });
        // The templates first, so that every statistic sees them.
        files.sort_by_key(|(n, _)| !crate::starts_with_ignore_case(n, "templates/"));
        let files = scoped(&files);
        let blocks: Vec<StatisticBlock> = files.iter().flat_map(|f| f.read("Statistic")).collect();
        (blocks.iter())
            .filter_map(|b| {
                let id = b.ids.clone()?;
                let statistic = Statistic::of(b);
                if statistic.is_none() {
                    log::error!("statistic {id} has no kind or resource that reads");
                }
                Some((id, statistic?))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statistic_is_what_its_template_makes_it() {
        let text = "[template Statistic]\n{\n\tstring ids\n\tstring stat_type = VARIABLE\n}\n\
            [template ResourceRateStatistic inherit = Statistic]\n{\n\tstat_type = RATE\n\tstring resource_ids\n}\n\
            [Statistic template = Statistic]\n{\n\tids = UNITS_KILLED\n}\n\
            [Statistic template = ResourceRateStatistic]\n{\n\tids = gold_rate\n\tresource_ids = gold\n}\n";
        let blocks: Vec<StatisticBlock> = crate::tests::read_all(text, "Statistic");
        let stats: Vec<_> = blocks.iter().filter_map(Statistic::of).collect();
        assert_eq!(stats, [Statistic::Count, Statistic::Rate(Id::from("gold"))]);
    }
}
