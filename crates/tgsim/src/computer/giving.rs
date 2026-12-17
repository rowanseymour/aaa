//! The goals that give money to allies unasked
//! ([team-commands#computer-allies-giving]).
//!
//! [team-commands#computer-allies-giving]: ../../../../docs/spec/team-commands.toml

use tgmap::Relation;

use super::picture::Picture;
use super::planner::{Goal, Key, Planner, Work};
use crate::Command;
use crate::economy::money;

pub(super) fn goals(planner: &mut Planner, picture: &Picture) -> Vec<Goal> {
    let give = planner.ego().goal_engine.give.clone();
    let (world, me) = (picture.world, picture.player);
    let mine = world.stockpile(me);
    let my_income = picture.money_rate();
    let mut out = Vec::new();
    for side in &world.sides.players {
        let to = side.id;
        if to == me || side.independent {
            continue;
        }
        // team-commands#money-goal-priority: 0 unless that side counts this one an ally.
        // Give Resources also asks it to count them one, or it's refused.
        if world.sides.relation(to, me) != Relation::Ally || !world.is_ally(me, to) {
            continue;
        }
        let theirs = world.stockpile(to);
        let their_income = picture.balance_of(to).net.get(money(&world.rules.economy));
        let priority = give.resource_without_request_base_priority
            + mine * give.resource_without_request_my_stockpile_mult
            + theirs * give.resource_without_request_their_stockpile_mult
            + my_income * give.resource_without_request_my_income_mult
            + their_income * give.resource_without_request_their_income_mult;
        // team-commands#unasked-gift-amount
        let share = give.resource_without_request_give_amount_base_mult
            + planner.fuzz(give.resource_without_request_give_amount_fuzzy_factor);
        let amount = ((mine - theirs) * share).ceil().max(0.0);
        out.push(Goal {
            key: Key::Give(to),
            priority,
            cost: 0.0,
            work: Work::Gift { to, amount },
        });
    }
    out
}

/// The gift a goal carried out gives, with `left` the money not paid
/// for the goals above it ([team-commands#gift-payment]): its amount
/// cut to that, or none when there's nothing left.
///
/// [team-commands#gift-payment]: ../../../../docs/spec/team-commands.toml
pub(super) fn gift(to: u32, amount: f32, left: f32) -> Option<Command> {
    let amount = amount.min(left.floor());
    (amount > 0.0).then_some(Command::GiveResources { to, amount })
}
