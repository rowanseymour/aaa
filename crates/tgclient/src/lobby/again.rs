//! Placing everyone afresh on a new choice of what's played
//! ([multiplayer#players-placed-again]).
//!
//! [multiplayer#players-placed-again]: https://github.com/rowanseymour/aak2/blob/main/docs/spec/multiplayer.toml

use std::collections::BTreeSet;

/// Someone placed afresh: the side they held, none for watching, and
/// what a saved game chosen lists for them by name, if it lists them: a
/// side, or none for listed with no side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Holder {
    pub(crate) held: Option<u32>,
    pub(crate) listed: Option<Option<u32>>,
}

/// Where each of `holders` lands, in order, none to watch, `was` and `now`
/// being the teams before and after that they may take sides on, each
/// with those sides in order, and `taken` the sides already held, to
/// which theirs are added. Those a saved game lists by name take theirs
/// first; the rest the same place on the same team, counting only teams
/// with sides, else that team's first free side, else the first free
/// side. Anyone watching goes on watching.
pub(crate) fn placed(
    was: &[Vec<u32>],
    now: &[Vec<u32>],
    holders: &[Holder],
    taken: &mut BTreeSet<u32>,
) -> Vec<Option<u32>> {
    let was: Vec<&Vec<u32>> = was.iter().filter(|t| !t.is_empty()).collect();
    let now: Vec<&Vec<u32>> = now.iter().filter(|t| !t.is_empty()).collect();
    let sides: Vec<u32> = now.iter().flat_map(|t| t.iter().copied()).collect();
    let mut placed = vec![None; holders.len()];
    let mut rest = Vec::new();
    for (i, holder) in holders.iter().enumerate() {
        match holder.listed {
            Some(Some(side)) if sides.contains(&side) && taken.insert(side) => {
                placed[i] = Some(side);
            }
            Some(None) => {}
            _ => rest.push(i),
        }
    }
    for i in rest {
        let Some(held) = holders[i].held else {
            continue;
        };
        let stood = (was.iter().enumerate())
            .find_map(|(t, team)| Some((t, team.iter().position(|&s| s == held)?)));
        let free = |s: &&u32| !taken.contains(*s);
        let on_team = stood.and_then(|(t, at)| {
            let team = now.get(t)?;
            (team.get(at).filter(free)).or_else(|| team.iter().find(free))
        });
        let side = on_team.or_else(|| sides.iter().find(free)).copied();
        if let Some(side) = side {
            taken.insert(side);
        }
        placed[i] = side;
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(side: Option<u32>) -> Holder {
        Holder {
            held: side,
            listed: None,
        }
    }

    #[test]
    fn each_keeps_their_place_on_their_team_else_its_first_free_side_else_any() {
        let was = [vec![1, 2], vec![3, 4]];
        let now = [vec![10, 11, 12], vec![], vec![13]];
        let holders = [held(Some(4)), held(Some(2)), held(Some(3)), held(None)];
        let placed = placed(&was, &now, &holders, &mut BTreeSet::new());
        // Second on the second team with sides is gone, so its first; the
        // first's second place stays; then the first free.
        assert_eq!(placed, [Some(13), Some(11), Some(10), None]);
    }

    #[test]
    fn those_a_save_lists_take_their_sides_first_or_watch() {
        let was = [vec![1, 2]];
        let now = [vec![10, 11]];
        let listed = |held, listed| Holder { held, listed };
        let holders = [
            held(Some(1)),
            listed(Some(2), Some(Some(10))),
            listed(None, Some(None)),
            // Listed with a side the save hasn't, placed as anyone.
            listed(None, Some(Some(99))),
        ];
        let mut taken = BTreeSet::new();
        let placed = placed(&was, &now, &holders, &mut taken);
        assert_eq!(placed, [Some(11), Some(10), None, None]);
        assert_eq!(taken, [10, 11].into());
    }

    #[test]
    fn nobody_lands_on_a_side_already_taken() {
        let mut taken = BTreeSet::from([10]);
        let placed = placed(&[vec![1]], &[vec![10]], &[held(Some(1))], &mut taken);
        assert_eq!(placed, [None]);
    }
}
