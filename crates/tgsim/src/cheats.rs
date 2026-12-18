//! The cheats a player gives as orders, each acting on their own side:
//! script-commands#cheat-kingdom-argument.

use serde::{Deserialize, Serialize};

use crate::World;

/// How long an item that comes to the front of a queue takes while
/// [`Cheat::NoWait`] is on: script-commands#no-wait-cheat.
pub(crate) const NO_WAIT_SECONDS: f32 = 1.0 / 32.0;

/// A cheat, as [`Command::Cheat`](crate::Command::Cheat) gives it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Cheat {
    /// Adds this much to the side's stockpile: script-commands#money-cheat.
    Money(f32),
    /// Adds this much to the side's general's experience:
    /// script-commands#experience-cheat.
    Experience(f32),
    /// Switches the no-waiting cheat, for every side:
    /// script-commands#no-wait-cheat.
    NoWait,
    /// Decides the side as won, or as lost: script-commands#win-lose-cheats.
    Decide { won: bool },
}

impl World {
    /// Carries out `cheat` for `player`.
    pub(crate) fn cheat(&mut self, player: u32, cheat: Cheat) {
        match cheat {
            Cheat::Money(amount) => {
                let has = self.stockpile(player);
                self.set_stockpile(player, has + amount);
            }
            Cheat::Experience(amount) => {
                let gain = amount * self.rules.experience_gains.faction_gain_multiplier;
                if let Some(commander) = self.commanders.get_mut(&player) {
                    let has = commander.experience;
                    commander.set(has + gain);
                }
            }
            Cheat::NoWait => self.no_wait = !self.no_wait,
            Cheat::Decide { won: true } => self.win(player),
            Cheat::Decide { won: false } => self.lose(player),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::experience::SpecialOp;
    use crate::testing::{commission, headquarters, order, run, truck};
    use crate::{Command, Outcome, Refused};

    fn cheat(w: &mut World, cheat: Cheat) {
        order(w, 1, Command::Cheat(cheat));
    }

    #[test]
    fn money_goes_to_the_stockpile_within_what_it_holds() {
        let mut w = headquarters();
        w.rules.economy.stockpile_max = 1000.0;
        w.set_stockpile(1, 50.0);
        cheat(&mut w, Cheat::Money(100.5));
        assert_eq!(w.stockpile(1), 150.5);
        cheat(&mut w, Cheat::Money(-500.0));
        assert_eq!(w.stockpile(1), 0.0);
        cheat(&mut w, Cheat::Money(5000.0));
        assert_eq!(w.stockpile(1), 1000.0);
        assert_eq!(w.stockpile(2), 0.0, "only the side giving it");
    }

    #[test]
    fn experience_goes_to_the_general_within_its_range() {
        let mut w = headquarters();
        w.rules.experience_gains.faction_gain_multiplier = 2.0;
        w.lead(1, 10.0, Some(300.0), Vec::new());
        cheat(&mut w, Cheat::Experience(100.0));
        assert_eq!(w.experience(1), Some(210.0));
        cheat(&mut w, Cheat::Experience(100.0));
        assert_eq!(w.experience(1), Some(300.0));
        cheat(&mut w, Cheat::Experience(-1000.0));
        assert_eq!(w.experience(1), Some(0.0));
        assert!(w.organizations.iter().all(|r| r.experience == 0.0));
    }

    #[test]
    fn no_waiting_makes_each_item_reaching_the_front_quick() {
        let template = truck().template.as_str().to_string();
        let mut w = headquarters();
        cheat(&mut w, Cheat::NoWait);
        order(&mut w, 1, commission(0, &template));
        order(&mut w, 1, commission(0, &template));
        run(&mut w, 0.2);
        assert!(w.buildings[0].queue.is_empty(), "both came out at once");
        cheat(&mut w, Cheat::NoWait);
        order(&mut w, 1, commission(0, &template));
        run(&mut w, 0.2);
        assert_eq!(w.buildings[0].queue.len(), 1, "it takes its time again");
    }

    #[test]
    fn no_waiting_leaves_an_item_under_way_its_time() {
        let template = truck().template.as_str().to_string();
        let mut w = headquarters();
        order(&mut w, 1, commission(0, &template));
        run(&mut w, 0.2);
        cheat(&mut w, Cheat::NoWait);
        run(&mut w, 0.2);
        assert_eq!(w.buildings[0].queue.len(), 1);
    }

    #[test]
    fn no_waiting_readies_special_operations_until_it_is_off() {
        let mut w = headquarters();
        let mut op = SpecialOp::new("strike".into(), 0.0, 100.0);
        op.left = 50.0;
        w.lead(1, 0.0, None, vec![op]);
        let resupply = tgdata::Operation::Enchant(tgdata::Enchantment {
            targets: tgdata::Targets::default(),
            area: 15.0,
            max_targets: 4,
            property: "property_resupply".into(),
            seconds: 30.0,
            kind: None,
            morale: 0.0,
            damage: Vec::new(),
            delay: 0.0,
        });
        w.rules.operations.insert("strike".into(), resupply);
        assert_eq!(w.may_operate(1, 0), Err(Refused::Recharging));
        cheat(&mut w, Cheat::NoWait);
        assert_eq!(w.may_operate(1, 0), Ok(()));
        cheat(&mut w, Cheat::NoWait);
        assert_eq!(w.may_operate(1, 0), Err(Refused::Recharging));
    }

    #[test]
    fn win_and_lose_decide_the_side_giving_them() {
        let mut w = headquarters();
        cheat(&mut w, Cheat::Decide { won: true });
        assert_eq!(w.outcome(1), Outcome::Won);
        cheat(&mut w, Cheat::Decide { won: false });
        assert_eq!(w.outcome(1), Outcome::Won, "already decided");
    }
}
