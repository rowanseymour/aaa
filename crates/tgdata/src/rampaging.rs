//! How regiments that rampage wander on their own
//! ([rampaging](https://github.com/rowanseymour/aak2/blob/main/docs/spec/rampaging.toml)).

use std::collections::HashMap;

use crate::{GameData, Id};

/// How a regiment rampages, from its template's organization component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rampage {
    /// The chance, 0 to 1, that it rests rather than sets off at a decision.
    pub wait_chance: f32,
    /// How many points it weighs in each set of candidates.
    pub points_to_try: u32,
    /// The angles, in degrees from its facing, it prefers to head between.
    pub direction: [f32; 2],
    /// The distances it prefers to go, as the data gives them: the larger
    /// may come first.
    pub distance: [f32; 2],
    /// The share of its members that may be away before it gathers them.
    pub max_detached_ratio: f32,
    /// Whether it attacks enemies near it.
    pub aggressive: bool,
}

impl Default for Rampage {
    /// The organization component's own defaults.
    fn default() -> Self {
        Rampage {
            wait_chance: 0.25,
            points_to_try: 50,
            direction: [-90.0, 90.0],
            distance: [10.0, 40.0],
            max_detached_ratio: 0.5,
            aggressive: true,
        }
    }
}

impl GameData {
    /// How each organization template that rampages does it, by template
    /// id; those that don't aren't listed.
    pub fn rampages(&self) -> HashMap<Id, Rampage> {
        let d = Rampage::default();
        self.by_template(|t| {
            let o = t.organization_component.as_ref()?;
            o.rampages.filter(|&r| r)?;
            Some(Rampage {
                wait_chance: o.rampage_wait_chance.unwrap_or(d.wait_chance),
                points_to_try: o.rampage_points_to_try.unwrap_or(d.points_to_try),
                direction: o.rampage_direction.unwrap_or(d.direction),
                distance: o.rampage_distance.unwrap_or(d.distance),
                max_detached_ratio: o.rampage_max_detached_ratio.unwrap_or(d.max_detached_ratio),
                aggressive: o.rampage_aggressive.unwrap_or(d.aggressive),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{empty, folder};

    #[test]
    fn a_template_that_rampages_takes_the_components_defaults_where_it_sets_none() {
        let dir = folder(
            "rampages",
            &[
                (
                    "index.lst",
                    "Templates/organization.tgi\nThings/herds.tgi\n",
                ),
                (
                    "Templates/organization.tgi",
                    "[template OrganizationComponent]\n{\n\tflag rampages = false\n\
                     \tfixed rampage_wait_chance = 25%\n\tpoint2 rampage_distance = 10, 40\n}\n",
                ),
                (
                    "Things/herds.tgi",
                    "[Thing]\n{\n\tIDS = herd\n\t[OrganizationComponent Template=OrganizationComponent]\n\
                     \t{\n\t\trampages = true\n\t\trampage_wait_chance = 75%\n\
                     \t\trampage_distance = 15, 4\n\t\trampage_aggressive = false\n\t}\n}\n\
                     [Thing]\n{\n\tIDS = regiment\n\t[OrganizationComponent Template=OrganizationComponent]\n\
                     \t{\n\t}\n}\n",
                ),
            ],
        );
        let mut game = empty();
        game.add_depot(&dir).unwrap();
        let rampages = game.rampages();
        assert_eq!(rampages.len(), 1);
        let herd = rampages[&"herd".into()];
        assert_eq!(herd.wait_chance, 0.75);
        assert_eq!(herd.distance, [15.0, 4.0]);
        assert_eq!((herd.points_to_try, herd.max_detached_ratio), (50, 0.5));
        assert!(!herd.aggressive);
        let _ = std::fs::remove_dir_all(dir);
    }
}
