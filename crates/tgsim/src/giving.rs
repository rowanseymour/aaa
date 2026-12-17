//! Sides giving money to their allies: [team
//! commands](../../../docs/spec/team-commands.toml#give-resources).

use crate::notices::Notice;
use crate::{Outcome, Refused, World};

impl World {
    /// Whether `player` may give `amount` money to `to`: an ally, and
    /// one that hasn't lost.
    pub(crate) fn may_give_resources(
        &self,
        player: u32,
        to: u32,
        amount: f32,
    ) -> Result<(), Refused> {
        if !self.is_ally(player, to) {
            return Err(Refused::InvalidTarget);
        }
        // team-commands#give-resources: nothing is given to a side that has lost.
        if self.outcome(to) == Outcome::Lost || amount.is_nan() || amount <= 0.0 {
            return Err(Refused::Unable);
        }
        Ok(())
    }

    /// Gives `to` up to `amount` of `player`'s money, cut to what it has,
    /// and tells them both.
    pub(crate) fn give_resources(
        &mut self,
        player: u32,
        to: u32,
        amount: f32,
    ) -> Result<(), Refused> {
        self.may_give_resources(player, to, amount)?;
        let amount = amount.min(self.stockpile(player)).floor();
        if amount <= 0.0 {
            return Err(Refused::Unaffordable);
        }
        self.spend(player, amount);
        let theirs = self.stockpile(to) + amount;
        self.set_stockpile(to, theirs);
        self.notices.push(Notice::Given { player, to, amount });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use crate::testing::{at_war, battle, rifle, soldier};

    /// Players 1, 2 its enemy, and 3 its ally, with room to stockpile.
    fn two_allies() -> World {
        let fighters = (0..3).map(|_| soldier(vec![rifle(1.0, 1.0)])).collect();
        let mut w = battle(&[1, 2, 3], fighters, at_war());
        w.rules.economy.stockpile_max = 1000.0;
        w
    }

    #[test]
    fn money_given_moves_to_the_ally_cut_to_what_it_has() {
        let mut w = two_allies();
        w.set_stockpile(1, 300.5);
        w.set_stockpile(3, 50.0);
        let give = |amount| Command::GiveResources { to: 3, amount };
        assert_eq!(w.apply(1, give(100.0)), Ok(()));
        assert_eq!((w.stockpile(1), w.stockpile(3)), (200.5, 150.0));
        // Cut to what it has, rounded down.
        assert_eq!(w.apply(1, give(500.0)), Ok(()));
        assert_eq!((w.stockpile(1), w.stockpile(3)), (0.5, 350.0));
        assert_eq!(w.apply(1, give(10.0)), Err(Refused::Unaffordable));
        let given: Vec<_> = (w.notices().iter())
            .filter_map(|n| match *n {
                Notice::Given {
                    player: 1,
                    to: 3,
                    amount,
                } => Some(amount),
                _ => None,
            })
            .collect();
        assert_eq!(given, [100.0, 200.0]);
    }

    #[test]
    fn money_given_is_kept_within_the_most_a_side_holds() {
        let mut w = two_allies();
        w.set_stockpile(1, 300.0);
        w.set_stockpile(3, 900.0);
        let give = Command::GiveResources {
            to: 3,
            amount: 300.0,
        };
        assert_eq!(w.apply(1, give), Ok(()));
        assert_eq!((w.stockpile(1), w.stockpile(3)), (0.0, 1000.0));
    }

    #[test]
    fn money_goes_only_to_an_ally_still_playing() {
        let mut w = two_allies();
        w.set_stockpile(1, 300.0);
        let give = |to, amount| Command::GiveResources { to, amount };
        assert_eq!(w.check(1, &give(1, 10.0)), Err(Refused::InvalidTarget));
        assert_eq!(w.check(1, &give(2, 10.0)), Err(Refused::InvalidTarget));
        assert_eq!(w.check(1, &give(9, 10.0)), Err(Refused::InvalidTarget));
        assert_eq!(w.check(1, &give(3, 0.0)), Err(Refused::Unable));
        assert_eq!(w.check(1, &give(3, f32::NAN)), Err(Refused::Unable));
        assert_eq!(w.check(1, &give(3, 10.0)), Ok(()));
        w.lose(3);
        assert_eq!(w.outcome(3), Outcome::Lost);
        assert_eq!(w.check(1, &give(3, 10.0)), Err(Refused::Unable));
    }
}
