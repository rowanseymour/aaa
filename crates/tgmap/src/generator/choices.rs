//! The choices sides leave open, drawn before a random map is generated.

use tgdata::Id;

use super::numbers::Numbers;

/// A side's colour, nation and general, each where it's set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    pub colour: Option<Id>,
    pub nation: Option<Id>,
    pub general: Option<Id>,
}

/// What open choices are drawn from.
#[derive(Debug, Clone, Default)]
pub struct Pool {
    /// In the order the data defines them.
    pub colours: Vec<Id>,
    /// In load order, each with its generals.
    pub nations: Vec<Drawable>,
}

/// A nation that can be drawn, with its generals.
#[derive(Debug, Clone)]
pub struct Drawable {
    pub id: Id,
    pub selectable: bool,
    /// In the nation's order, each with whether it can be drawn.
    pub generals: Vec<(Id, bool)>,
}

/// Settles each of `sides`' open choices in turn: its colour, its nation,
/// then its general.
pub fn draw(sides: &mut [Choices], pool: &Pool, numbers: &mut Numbers) {
    let mut left: Vec<Id> = Vec::new();
    let any_nation = pool.nations.iter().any(|n| n.selectable);
    for side in sides {
        if side.colour.is_none() && !pool.colours.is_empty() {
            if left.is_empty() {
                left.clone_from(&pool.colours);
            }
            side.colour = Some(left.remove(numbers.pick(left.len())));
        }
        if side.nation.is_none() && any_nation {
            side.nation = loop {
                let nation = &pool.nations[numbers.pick(pool.nations.len())];
                if nation.selectable {
                    break Some(nation.id.clone());
                }
            };
        }
        if side.general.is_some() {
            continue;
        }
        let nation =
            (side.nation.as_ref()).and_then(|id| pool.nations.iter().find(|n| n.id == *id));
        let generals: Vec<&Id> = (nation.iter())
            .flat_map(|n| &n.generals)
            .filter(|(_, selectable)| *selectable)
            .map(|(id, _)| id)
            .collect();
        side.general = match generals.len() {
            0 => None,
            1 => Some(generals[0].clone()),
            n => Some(generals[numbers.pick(n)].clone()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> Pool {
        let ids = |names: &[&str]| names.iter().map(|n| Id::from(*n)).collect::<Vec<_>>();
        Pool {
            colours: ids(&["blue", "red"]),
            nations: vec![
                Drawable {
                    id: Id::from("hidden"),
                    selectable: false,
                    generals: Vec::new(),
                },
                Drawable {
                    id: Id::from("shown"),
                    selectable: true,
                    generals: vec![(Id::from("one"), true), (Id::from("secret"), false)],
                },
            ],
        }
    }

    #[test]
    fn open_choices_are_drawn_and_set_ones_kept() {
        let mut sides = vec![
            Choices::default(),
            Choices {
                colour: Some(Id::from("blue")),
                ..Choices::default()
            },
            Choices::default(),
            Choices::default(),
        ];
        draw(&mut sides, &pool(), &mut Numbers::seeded(7));
        for side in &sides {
            assert_eq!(side.nation, Some(Id::from("shown")));
            // The only selectable general, with no draw.
            assert_eq!(side.general, Some(Id::from("one")));
        }
        assert_eq!(sides[1].colour, Some(Id::from("blue")));
        // Without replacement, then refilled.
        assert_ne!(sides[0].colour, sides[2].colour);
        assert!(sides[3].colour.is_some());
    }
}
