//! The World War II campaign: a map of territories that sides own, armies
//! standing in them, and the turns the sides take moving armies and buying
//! with their money. `docs/spec/world-war.toml` is what it's built to; what
//! happens when a battle is settled is from `docs/spec/world-war-battles.toml`.
//!
//! Battles themselves aren't played here: an attack on a defended territory
//! leaves it [pending](Campaign::pending_battle), and the turn can't end
//! until something settles it.

use std::collections::HashMap;

use tgdata::{Destroy, DynamicCampaign, Id, MetaGameArmy, MetaGameMap, MgDivision, TerritoryKind};

#[cfg(test)]
mod tests;

/// A side, by its place in the campaign's order.
pub type Side = usize;
/// A territory, by its place in the map's list.
pub type Place = usize;
/// An army, by the number it's given when it's placed.
pub type ArmyId = u32;

/// What doesn't change over a campaign: its sides, its map and the army
/// types and divisions there are.
#[derive(Debug, Clone)]
pub struct Rules {
    pub id: Id,
    pub sides: Vec<SideRules>,
    /// The side the player plays.
    pub player: Side,
    pub territories: Vec<TerritoryRules>,
    pub armies: HashMap<Id, ArmyType>,
    pub divisions: HashMap<Id, DivisionType>,
    /// The month (1 to 12) and year of round 1.
    pub month: u32,
    pub year: i32,
    pub attacking_destroy: Destroy,
    pub defending_destroy: Destroy,
    /// The side each territory goes back to when it or an ally takes it.
    pub liberates: Vec<Option<Side>>,
}

/// One of a campaign's sides.
#[derive(Debug, Clone)]
pub struct SideRules {
    pub id: Id,
    pub name: String,
    pub capital: Option<Place>,
    /// Sides of the same team are allies; with none, it's alone.
    pub team: Option<usize>,
    /// How many enemies have to have lost their capitals for it to win.
    pub capital_captures: u32,
    pub shop: tgdata::Shop,
}

/// One of the map's territories.
#[derive(Debug, Clone)]
pub struct TerritoryRules {
    pub id: Id,
    pub name: String,
    pub kind: TerritoryKind,
    pub production: i64,
    /// Those it's next to, in the order it lists them.
    pub links: Vec<Place>,
    /// For a second picture of a territory, the territory.
    pub stands_for: Option<Place>,
}

/// What an army of a type is.
#[derive(Debug, Clone)]
pub struct ArmyType {
    pub name: String,
    pub movement: u32,
    pub damage: f32,
    pub preference: i32,
    pub capturable: bool,
    pub upgradable: bool,
    pub divisions: Vec<Id>,
}

impl ArmyType {
    fn of(a: &MetaGameArmy) -> Self {
        ArmyType {
            name: a.name.clone(),
            movement: a.movement,
            damage: a.damage,
            preference: a.matching_preference,
            capturable: a.capturable,
            upgradable: a.upgradable,
            divisions: a.divisions.clone(),
        }
    }
}

/// What a division is.
#[derive(Debug, Clone)]
pub struct DivisionType {
    pub name: String,
    pub damage: f32,
    pub prerequisites: Vec<Id>,
}

/// How a campaign stands.
#[derive(Debug, Clone)]
pub struct Campaign {
    pub rules: Rules,
    /// The side whose turn it is.
    pub turn: Side,
    /// From 1, a month each.
    pub round: u32,
    pub sides: Vec<SideState>,
    /// Who owns each territory.
    pub owners: Vec<Option<Side>>,
    /// In the order they came to where they stand.
    pub armies: Vec<Army>,
    next_army: ArmyId,
    /// The side that's won, once one has.
    pub winner: Option<Side>,
    /// What's been posted since [`Campaign::take_posted`] last took it.
    posted: Vec<Posted>,
    /// For anything left to chance.
    random: u64,
}

/// What a side has.
#[derive(Debug, Clone, Default)]
pub struct SideState {
    pub money: i64,
    pub technologies: Vec<Id>,
    /// Battles it's fought against defenders this turn.
    pub battles: u32,
}

/// An army on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Army {
    pub id: ArmyId,
    /// Its type's template.
    pub kind: Id,
    pub owner: Side,
    pub at: Place,
    pub divisions: Vec<Id>,
    /// Where it's been this turn, from where it started to where it is.
    pub path: Vec<Place>,
    /// Whether it's fought a battle this turn.
    pub fought: bool,
}

/// How an order to a territory comes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// Into a friendly territory.
    Friendly,
    /// Into a hostile one with no defending strength, to be taken when the
    /// turn passes.
    Undefended,
    /// Into a defended one: the battle there is pending.
    Defended,
}

/// What an order asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Move,
    Attack,
}

/// Why an order was refused, for the message that says so.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// The army isn't the side's.
    NotOwned(ArmyId, Side),
    /// The army never moves.
    CannotMove(ArmyId),
    /// The army can't get there.
    CannotReach(ArmyId, Place),
    NotFriendly(Place),
    NotEnemy(Place),
    /// The side has fought its battle this turn.
    NoAttacksLeft,
    /// Another territory's battle is pending.
    PendingElsewhere,
    InsufficientMoney,
    /// Armies are bought only with the capital held.
    NoCapital,
}

/// A refusal, or none where the order is refused without a word.
pub type Refused = Option<Refusal>;

/// What happens on the map, for its log.
#[derive(Debug, Clone, PartialEq)]
pub enum Posted {
    EndsTurn(Side),
    BoughtTechnology(Side, Id),
    BoughtArmy(Side, Id),
    Upgraded(Side, Id),
    Moved {
        side: Side,
        army: ArmyId,
        to: Place,
        arrival: Arrival,
    },
    /// A battle settled: `attacker` won or lost at `place`, which `owner`
    /// held, its capital if `capital` says so.
    Settled {
        attacker: Side,
        place: Place,
        owner: Option<Side>,
        capital: bool,
        won: bool,
    },
    /// An order refused, which only `side` sees.
    Refused(Side, Refusal),
}

impl Campaign {
    /// A campaign as it starts, from its definitions; `seed` sets what's
    /// left to chance. Fails where the map or the player's side is missing;
    /// other faults in the data are warned of and passed over.
    pub fn new(
        campaign: &DynamicCampaign,
        map: &MetaGameMap,
        armies: &HashMap<Id, MetaGameArmy>,
        divisions: &HashMap<Id, MgDivision>,
        seed: u64,
    ) -> Result<Campaign, String> {
        let rules = Rules::new(campaign, map, armies, divisions)?;
        let mut owners: Vec<Option<Side>> = vec![None; rules.territories.len()];
        let mut placed = Vec::new();
        for (side, k) in campaign.kingdoms.iter().enumerate() {
            for t in &k.territories {
                let Some(place) = rules.place(&t.id) else {
                    log::warn!("{}: {} isn't on the map", k.id, t.id);
                    continue;
                };
                match owners[place] {
                    Some(other) => log::warn!(
                        "{} is listed by {} and {}",
                        t.id,
                        rules.sides[other].id,
                        k.id
                    ),
                    None => owners[place] = Some(side),
                }
                for kind in &t.armies {
                    match rules.armies.contains_key(kind) {
                        true => placed.push((kind.clone(), side, place)),
                        false => log::warn!("{}: no army {kind}", t.id),
                    }
                }
            }
        }
        let sides = (campaign.kingdoms.iter())
            .map(|k| SideState {
                money: k.starting_money,
                ..SideState::default()
            })
            .collect();
        let mut c = Campaign {
            rules,
            turn: 0,
            round: 1,
            sides,
            owners,
            armies: Vec::new(),
            next_army: 1,
            winner: None,
            posted: Vec::new(),
            random: seed | 1,
        };
        for (kind, side, place) in placed {
            c.place_army(kind, side, place);
        }
        Ok(c)
    }

    /// What's been posted since this was last asked, oldest first.
    pub fn take_posted(&mut self) -> Vec<Posted> {
        std::mem::take(&mut self.posted)
    }

    /// The month (1 to 12) and year of the current round.
    pub fn date(&self) -> (u32, i32) {
        let months = self.rules.month - 1 + self.round.saturating_sub(1);
        (months % 12 + 1, self.rules.year + (months / 12) as i32)
    }

    /// Whether `a` and `b` are the same side or on the same team.
    pub fn allies(&self, a: Side, b: Side) -> bool {
        let team = |s: Side| self.rules.sides[s].team;
        a == b || team(a).is_some_and(|t| team(b) == Some(t))
    }

    /// Whether `place` is owned by `side` or one of its allies.
    pub fn friendly(&self, side: Side, place: Place) -> bool {
        self.owners[place].is_some_and(|o| self.allies(side, o))
    }

    /// What `side` is paid each round.
    pub fn income(&self, side: Side) -> i64 {
        (self.owners.iter().zip(&self.rules.territories))
            .filter(|(o, _)| **o == Some(side))
            .map(|(_, t)| t.production)
            .sum()
    }

    pub fn army(&self, id: ArmyId) -> Option<&Army> {
        self.armies.iter().find(|a| a.id == id)
    }

    /// The type of an army, which every army placed has.
    pub fn army_type(&self, army: &Army) -> &ArmyType {
        &self.rules.armies[&army.kind]
    }

    /// The armies standing in `place`, in the order they came.
    pub fn armies_in(&self, place: Place) -> impl Iterator<Item = &Army> {
        self.armies.iter().filter(move |a| a.at == place)
    }

    /// An army's part in its territory's defence, and in battles.
    pub fn strength(&self, army: &Army) -> f32 {
        let divisions = (army.divisions.iter())
            .filter_map(|d| self.rules.divisions.get(d))
            .map(|d| d.damage);
        self.army_type(army).damage + divisions.sum::<f32>()
    }

    /// Whether the army is one of `place`'s attackers: its side is an
    /// enemy of the owner's, or there's no owner.
    fn attacks(&self, army: &Army, place: Place) -> bool {
        self.owners[place].is_none_or(|o| !self.allies(o, army.owner))
    }

    /// The summed strength of `place`'s defenders: the armies its owner
    /// doesn't count as enemies.
    pub fn defending_strength(&self, place: Place) -> f32 {
        if self.owners[place].is_none() {
            return 0.0;
        }
        (self.armies_in(place))
            .filter(|a| !self.attacks(a, place))
            .map(|a| self.strength(a))
            .sum()
    }

    /// The territory whose battle is pending: the first with attackers and
    /// defending strength.
    pub fn pending_battle(&self) -> Option<Place> {
        (0..self.owners.len()).find(|&p| {
            self.armies_in(p).any(|a| self.attacks(a, p)) && self.defending_strength(p) > 0.0
        })
    }

    /// How many more links an army can cross this turn.
    pub fn moves_left(&self, army: &Army) -> u32 {
        if army.fought || !self.friendly(army.owner, army.at) {
            return 0;
        }
        let crossed = army.path.len().saturating_sub(1) as u32;
        self.army_type(army).movement.saturating_sub(crossed)
    }

    /// The territories an army could be ordered to now, whether to move or
    /// to attack, each with the way it would go from where it is.
    pub fn reach(&self, army: &Army) -> Vec<Place> {
        (0..self.owners.len())
            .filter(|&p| p != army.at && self.rules.territories[p].kind == TerritoryKind::Normal)
            .filter(|&p| self.route(army, p).is_some())
            .collect()
    }

    /// The way an army would go to `to`, from where it started the turn:
    /// where it is now, then those it would pass through, then `to`.
    fn route(&self, army: &Army, to: Place) -> Option<Vec<Place>> {
        let movement = self.army_type(army).movement;
        let start = *army.path.first().unwrap_or(&army.at);
        let from_here = self.shortest(army.owner, army.at, to, self.moves_left(army));
        let way = match from_here {
            Some(way) => army.path[..army.path.len().saturating_sub(1)]
                .iter()
                .copied()
                .chain(way)
                .collect(),
            None => self.shortest(army.owner, start, to, movement)?,
        };
        Some(retraced(way))
    }

    /// The shortest chain of links from `from` to `to` of at most `most`
    /// links, every territory on the way friendly to `side`.
    fn shortest(&self, side: Side, from: Place, to: Place, most: u32) -> Option<Vec<Place>> {
        let mut came: HashMap<Place, Place> = HashMap::new();
        let mut ring = vec![from];
        let mut seen = vec![false; self.owners.len()];
        seen[from] = true;
        for _ in 0..=most {
            if seen[to] {
                let mut way = vec![to];
                while let Some(&back) = way.last().and_then(|p| came.get(p)) {
                    way.push(back);
                }
                way.reverse();
                return Some(way);
            }
            let mut next = Vec::new();
            for &p in &ring {
                if p != from && !self.friendly(side, p) {
                    continue;
                }
                for &n in &self.rules.territories[p].links {
                    if !seen[n] {
                        seen[n] = true;
                        came.insert(n, p);
                        next.push(n);
                    }
                }
            }
            ring = next;
        }
        None
    }

    /// The order clicking `to` with an army selected gives: Move where
    /// it's friendly to the army's side, else Attack.
    pub fn order_for(&self, army: &Army, to: Place) -> Order {
        match self.friendly(army.owner, self.rules.stands_for(to)) {
            true => Order::Move,
            false => Order::Attack,
        }
    }

    /// Orders `side`'s army `id` into `to`, as `order` asks or else
    /// whichever applies.
    pub fn order(
        &mut self,
        side: Side,
        id: ArmyId,
        to: Place,
        order: Option<Order>,
    ) -> Result<Arrival, Refused> {
        let result = self.try_order(side, id, to, order);
        self.refused(side, &result);
        result
    }

    fn try_order(
        &self,
        side: Side,
        id: ArmyId,
        to: Place,
        order: Option<Order>,
    ) -> Result<Arrival, Refused> {
        if side != self.turn || self.winner.is_some() {
            return Err(None);
        }
        let army = self.army(id).ok_or(Some(Refusal::NotOwned(id, side)))?;
        if army.owner != side {
            return Err(Some(Refusal::NotOwned(id, side)));
        }
        let to = self.rules.stands_for(to);
        if self.army_type(army).movement == 0 {
            return Err(Some(Refusal::CannotMove(id)));
        }
        if army.fought {
            return Err(None);
        }
        let reachable = self.rules.territories[to].kind == TerritoryKind::Normal;
        if !reachable || (to != army.at && self.route(army, to).is_none()) {
            return Err(Some(Refusal::CannotReach(id, to)));
        }
        let friendly = self.friendly(side, to);
        match order.unwrap_or(self.order_for(army, to)) {
            Order::Move if !friendly => return Err(Some(Refusal::NotFriendly(to))),
            Order::Attack if friendly => return Err(Some(Refusal::NotEnemy(to))),
            _ => {}
        }
        if friendly {
            return Ok(Arrival::Friendly);
        }
        if self.defending_strength(to) <= 0.0 {
            return Ok(Arrival::Undefended);
        }
        if self.sides[side].battles > 0 {
            return Err(Some(Refusal::NoAttacksLeft));
        }
        if let Some(pending) = self.pending_battle().filter(|&p| p != to) {
            let mut attackers = self.armies_in(pending).filter(|a| self.attacks(a, pending));
            let only = attackers.next().filter(|_| attackers.next().is_none());
            if only.is_none_or(|a| a.id != id) {
                return Err(Some(Refusal::PendingElsewhere));
            }
        }
        Ok(Arrival::Defended)
    }

    /// Carries out an order [`Campaign::try_order`] allowed.
    pub(crate) fn go(&mut self, id: ArmyId, to: Place) -> Option<()> {
        let to = self.rules.stands_for(to);
        let i = self.armies.iter().position(|a| a.id == id)?;
        let way = match to == self.armies[i].at {
            true => self.armies[i].path.clone(),
            false => self.route(&self.armies[i], to)?,
        };
        let mut army = self.armies.remove(i);
        army.at = to;
        army.path = way;
        self.armies.push(army);
        Some(())
    }

    fn refused<T>(&mut self, side: Side, result: &Result<T, Refused>) {
        if let Err(Some(refusal)) = result {
            self.posted.push(Posted::Refused(side, refusal.clone()));
        }
    }

    /// [`Campaign::order`], then carried out where it's allowed.
    pub fn command(
        &mut self,
        side: Side,
        id: ArmyId,
        to: Place,
        order: Option<Order>,
    ) -> Result<Arrival, Refused> {
        let arrival = self.order(side, id, to, order)?;
        let from = self.army(id).map(|a| a.at);
        self.go(id, to);
        let to = self.rules.stands_for(to);
        if from != Some(to) {
            self.posted.push(Posted::Moved {
                side,
                army: id,
                to,
                arrival,
            });
        }
        Ok(arrival)
    }

    /// Buys an army of the template `kind` from `side`'s shop, placed in
    /// its capital, and says which it is.
    pub fn buy_army(&mut self, side: Side, kind: &Id) -> Result<ArmyId, Refused> {
        let result = self.try_buy_army(side, kind);
        self.refused(side, &result);
        let (cost, owner, capital) = result?;
        self.sides[side].money -= cost;
        self.posted.push(Posted::BoughtArmy(side, kind.clone()));
        Ok(self.place_army(kind.clone(), owner, capital))
    }

    fn try_buy_army(&self, side: Side, kind: &Id) -> Result<(i64, Side, Place), Refused> {
        if side != self.turn || self.winner.is_some() || !self.rules.armies.contains_key(kind) {
            return Err(None);
        }
        let cost = self.price(&self.rules.sides[side].shop.armies, kind)?;
        if cost > self.sides[side].money {
            return Err(Some(Refusal::InsufficientMoney));
        }
        let capital = self.rules.sides[side].capital;
        let held = capital.and_then(|c| Some((self.owners[c]?, c)));
        match held {
            Some((owner, capital)) if self.allies(side, owner) => Ok((cost, owner, capital)),
            _ => Err(Some(Refusal::NoCapital)),
        }
    }

    fn price(&self, list: &[(Id, i64)], id: &Id) -> Result<i64, Refused> {
        let found = list.iter().find(|(i, _)| i == id);
        found.map(|(_, cost)| *cost).ok_or(None)
    }

    /// Buys a technology from `side`'s shop: one it has already only costs.
    pub fn buy_technology(&mut self, side: Side, technology: &Id) -> Result<(), Refused> {
        let result = self.try_buy_technology(side, technology);
        self.refused(side, &result);
        let cost = result?;
        let state = &mut self.sides[side];
        state.money -= cost;
        if !state.technologies.contains(technology) {
            state.technologies.push(technology.clone());
        }
        (self.posted).push(Posted::BoughtTechnology(side, technology.clone()));
        Ok(())
    }

    fn try_buy_technology(&self, side: Side, technology: &Id) -> Result<i64, Refused> {
        if side != self.turn || self.winner.is_some() {
            return Err(None);
        }
        let cost = self.price(&self.rules.sides[side].shop.technologies, technology)?;
        match cost > self.sides[side].money {
            true => Err(Some(Refusal::InsufficientMoney)),
            false => Ok(cost),
        }
    }

    /// The divisions from its side's shop `army` can be given now, each
    /// with its cost, in the shop's order.
    pub fn upgrades(&self, army: &Army) -> Vec<(Id, i64)> {
        if !self.army_type(army).upgradable {
            return Vec::new();
        }
        let shop = &self.rules.sides[army.owner].shop.divisions;
        (shop.iter())
            .filter(|(d, _)| self.takes(&army.divisions, d))
            .cloned()
            .collect()
    }

    /// Whether an army with `had` can be given `division`.
    fn takes(&self, had: &[Id], division: &Id) -> bool {
        let needs = (self.rules.divisions.get(division)).map_or(&[][..], |d| &d.prerequisites);
        !had.contains(division) && needs.iter().all(|n| had.contains(n))
    }

    /// Gives `side`'s army `id` a division from the side's shop.
    pub fn upgrade(&mut self, side: Side, id: ArmyId, division: &Id) -> Result<(), Refused> {
        let result = self.try_upgrade(side, id, |c, army| {
            let found = c.upgrades(army).into_iter().find(|(d, _)| d == division);
            found.into_iter().collect()
        });
        self.refused(side, &result);
        self.give(side, id, result?);
        Ok(())
    }

    /// Gives `side`'s army `id` every division it can take, those it gains
    /// counting towards the ones after, or none if they cost too much.
    pub fn upgrade_all(&mut self, side: Side, id: ArmyId) -> Result<(), Refused> {
        let result = self.try_upgrade(side, id, |c, army| {
            if !c.army_type(army).upgradable {
                return Vec::new();
            }
            let shop = &c.rules.sides[army.owner].shop.divisions;
            let mut had = army.divisions.clone();
            let mut gained = Vec::new();
            while let Some((d, cost)) = shop.iter().find(|(d, _)| c.takes(&had, d)) {
                had.push(d.clone());
                gained.push((d.clone(), *cost));
            }
            gained
        });
        self.refused(side, &result);
        self.give(side, id, result?);
        Ok(())
    }

    fn try_upgrade(
        &self,
        side: Side,
        id: ArmyId,
        divisions: impl Fn(&Campaign, &Army) -> Vec<(Id, i64)>,
    ) -> Result<Vec<(Id, i64)>, Refused> {
        if side != self.turn || self.winner.is_some() {
            return Err(None);
        }
        let army = self.army(id).ok_or(None)?;
        if army.owner != side {
            return Err(Some(Refusal::NotOwned(id, side)));
        }
        let divisions = divisions(self, army);
        if divisions.is_empty() {
            return Err(None);
        }
        let cost: i64 = divisions.iter().map(|(_, c)| c).sum();
        match cost > self.sides[side].money {
            true => Err(Some(Refusal::InsufficientMoney)),
            false => Ok(divisions),
        }
    }

    fn give(&mut self, side: Side, id: ArmyId, divisions: Vec<(Id, i64)>) {
        for (division, cost) in divisions {
            self.sides[side].money -= cost;
            self.armies_mut(id)
                .for_each(|a| a.divisions.push(division.clone()));
            self.posted.push(Posted::Upgraded(side, division));
        }
        self.retype(id);
    }

    /// Gives an army the type in its side's shop that its divisions look
    /// most like, where that's more like them than its own.
    fn retype(&mut self, id: ArmyId) {
        let Some(army) = self.army(id) else {
            return;
        };
        let own = self.army_type(army).preference;
        let shop = &self.rules.sides[army.owner].shop.armies;
        let best = (shop.iter())
            .filter_map(|(kind, _)| Some((kind, self.rules.armies.get(kind)?)))
            .filter(|(_, t)| t.divisions.iter().all(|d| army.divisions.contains(d)))
            .min_by_key(|(_, t)| t.preference)
            .filter(|(_, t)| t.preference < own)
            .map(|(kind, _)| kind.clone());
        if let Some(kind) = best {
            self.armies_mut(id).for_each(|a| a.kind = kind.clone());
        }
    }

    fn place_army(&mut self, kind: Id, owner: Side, at: Place) -> ArmyId {
        let id = self.next_army;
        self.next_army += 1;
        let divisions = self.rules.armies[&kind].divisions.clone();
        self.armies.push(Army {
            id,
            kind,
            owner,
            at,
            divisions,
            path: vec![at],
            fought: false,
        });
        id
    }

    /// Ends `side`'s turn, passing play on; refused while a battle is
    /// pending.
    pub fn end_turn(&mut self, side: Side) -> Result<(), Refused> {
        if side != self.turn || self.winner.is_some() || self.pending_battle().is_some() {
            return Err(None);
        }
        self.posted.push(Posted::EndsTurn(side));
        // Every side but one could be passed over at most once a round.
        for _ in 0..=self.sides.len() {
            self.pass();
            if self.winner.is_some() || !self.skipped(self.turn) {
                break;
            }
        }
        Ok(())
    }

    /// Passes play from the side whose turn it is to the next.
    fn pass(&mut self) {
        let next = (self.turn + 1) % self.sides.len();
        self.sides.iter_mut().for_each(|s| s.battles = 0);
        for place in 0..self.owners.len() {
            let attacked = self.armies_in(place).any(|a| self.attacks(a, place));
            if attacked && self.defending_strength(place) <= 0.0 {
                self.attackers_win(place);
            }
        }
        for army in &mut self.armies {
            army.path = vec![army.at];
            army.fought = false;
        }
        if next <= self.turn {
            self.round += 1;
            for side in 0..self.sides.len() {
                self.sides[side].money += self.income(side);
            }
        }
        self.turn = next;
        self.check_victory();
    }

    /// Whether `side` is passed over when its turn comes: its capital is
    /// lost and it has no army that moves.
    fn skipped(&self, side: Side) -> bool {
        let moves = (self.armies.iter()).any(|a| a.owner == side && self.army_type(a).movement > 0);
        self.lost_capital(side) && !moves
    }

    /// Whether `side`'s capital is owned by nobody or by an enemy.
    pub fn lost_capital(&self, side: Side) -> bool {
        let Some(capital) = self.rules.sides[side].capital else {
            return false;
        };
        self.owners[capital].is_none_or(|o| !self.allies(side, o))
    }

    /// Settles `place` as won by its attackers: capitals change hands,
    /// defenders that can't move are destroyed, else as the campaign says,
    /// the rest retreat, and the attackers take it.
    fn attackers_win(&mut self, place: Place) {
        let old = self.owners[place];
        let Some(attacker) = (self.armies_in(place))
            .find(|a| self.attacks(a, place))
            .map(|a| a.owner)
        else {
            return;
        };
        let owner = match self.rules.liberates[place] {
            Some(to) if self.allies(attacker, to) => to,
            _ => attacker,
        };
        let capital = old.is_some_and(|o| self.rules.sides[o].capital == Some(place));
        self.posted.push(Posted::Settled {
            attacker,
            place,
            owner: old,
            capital,
            won: true,
        });
        let defenders: Vec<ArmyId> = (self.armies_in(place))
            .filter(|a| !self.attacks(a, place))
            .map(|a| a.id)
            .collect();
        let (mut stuck, mut left) = (Vec::new(), Vec::new());
        for id in defenders {
            let Some(army) = self.army(id) else {
                continue;
            };
            let kind = self.army_type(army);
            match (kind.capturable, kind.movement) {
                (true, _) => self.armies_mut(id).for_each(|a| a.owner = owner),
                (false, 0) => stuck.push(id),
                _ => left.push(id),
            }
        }
        if stuck.is_empty() {
            stuck = self.chosen(self.rules.defending_destroy, &left);
            left.retain(|id| !stuck.contains(id));
        }
        stuck.into_iter().for_each(|id| self.destroy(id));
        let retreat = old.and_then(|o| self.retreat(place, o));
        for id in left {
            match retreat {
                Some(to) => self.relocate(id, to),
                None => self.destroy(id),
            }
        }
        self.owners[place] = Some(owner);
        self.check_victory();
    }

    /// Where the defenders of `place`, which `old` owned, retreat to: the
    /// linked territory, owned by a side that isn't `old`'s enemy, with the
    /// most defending strength, the first on a tie.
    fn retreat(&self, place: Place, old: Side) -> Option<Place> {
        let mut best: Option<(Place, f32)> = None;
        for &p in &self.rules.territories[place].links {
            if !self.owners[p].is_some_and(|o| self.allies(o, old)) {
                continue;
            }
            let strength = self.defending_strength(p);
            if best.is_none_or(|(_, b)| strength > b) {
                best = Some((p, strength));
            }
        }
        best.map(|(p, _)| p)
    }

    /// Which of the losing armies `ids` `destroy` picks.
    fn chosen(&mut self, destroy: Destroy, ids: &[ArmyId]) -> Vec<ArmyId> {
        let armies: Vec<&Army> = ids.iter().filter_map(|&id| self.army(id)).collect();
        // The later of those that tie, as the last kept.
        let last_by = |key: &dyn Fn(&Army) -> f32, most: bool| {
            let mut best: Option<(&Army, f32)> = None;
            for &a in &armies {
                let k = key(a);
                if best.is_none_or(|(_, b)| if most { k >= b } else { k <= b }) {
                    best = Some((a, k));
                }
            }
            best.map(|(a, _)| a.id).into_iter().collect::<Vec<_>>()
        };
        let cost = |a: &Army| -> f32 {
            let shop = &self.rules.sides[a.owner].shop.divisions;
            let costs = a
                .divisions
                .iter()
                .filter_map(|d| shop.iter().find(|(s, _)| s == d));
            costs.map(|(_, c)| *c as f32).sum()
        };
        match destroy {
            Destroy::None => Vec::new(),
            Destroy::First => ids.first().copied().into_iter().collect(),
            Destroy::Weakest => last_by(&|a| self.strength(a), false),
            Destroy::Strongest => last_by(&|a| self.strength(a), true),
            Destroy::LeastExpensive => last_by(&cost, false),
            Destroy::MostExpensive => last_by(&cost, true),
            Destroy::All => ids.to_vec(),
            Destroy::Random if ids.is_empty() => Vec::new(),
            Destroy::Random => vec![ids[self.roll(ids.len())]],
        }
    }

    fn armies_mut(&mut self, id: ArmyId) -> impl Iterator<Item = &mut Army> {
        self.armies.iter_mut().filter(move |a| a.id == id)
    }

    /// Takes an army to `to` other than by an order, as a retreat does.
    fn relocate(&mut self, id: ArmyId, to: Place) {
        if let Some(i) = self.armies.iter().position(|a| a.id == id) {
            let mut army = self.armies.remove(i);
            army.at = to;
            army.path = vec![to];
            self.armies.push(army);
        }
    }

    fn destroy(&mut self, id: ArmyId) {
        self.armies.retain(|a| a.id != id);
    }

    /// Sets the winner, if a side has won: enough of its enemies have lost
    /// their capitals.
    fn check_victory(&mut self) {
        if self.winner.is_some() {
            return;
        }
        let sides = 0..self.sides.len();
        self.winner = sides.clone().find(|&s| {
            let needed = self.rules.sides[s].capital_captures;
            let lost = (sides.clone())
                .filter(|&e| !self.allies(s, e) && self.lost_capital(e))
                .count();
            needed > 0 && lost >= needed as usize
        });
    }

    /// A number from 0 up to but not including `below`, from the
    /// campaign's random numbers.
    fn roll(&mut self, below: usize) -> usize {
        // xorshift64
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.random = x;
        (x % below.max(1) as u64) as usize
    }
}

/// A way with any loop cut out: going back to a territory it passed
/// through undoes the links since.
fn retraced(way: Vec<Place>) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for p in way {
        match out.iter().position(|&q| q == p) {
            Some(i) => out.truncate(i + 1),
            None => out.push(p),
        }
    }
    out
}

impl Rules {
    fn new(
        campaign: &DynamicCampaign,
        map: &MetaGameMap,
        armies: &HashMap<Id, MetaGameArmy>,
        divisions: &HashMap<Id, MgDivision>,
    ) -> Result<Rules, String> {
        let index: HashMap<&Id, Place> = (map.territories.iter().enumerate())
            .rev()
            .map(|(i, t)| (&t.id, i))
            .collect();
        let find = |id: &Id| index.get(id).copied();
        let mut territories: Vec<TerritoryRules> = (map.territories.iter())
            .map(|t| TerritoryRules {
                id: t.id.clone(),
                name: t.name.clone(),
                kind: t.kind,
                production: t.production,
                links: Vec::new(),
                stands_for: None,
            })
            .collect();
        for (i, t) in map.territories.iter().enumerate() {
            let linked = (t.links.iter()).filter_map(|l| match find(&l.territory) {
                Some(p) => Some(p),
                None => {
                    log::warn!("{}: no territory {} to link to", t.id, l.territory);
                    None
                }
            });
            match t.kind {
                TerritoryKind::Normal => territories[i].links = linked.collect(),
                TerritoryKind::Alias => territories[i].stands_for = linked.into_iter().next(),
                _ => {}
            }
        }
        let kinds: Vec<TerritoryKind> = territories.iter().map(|t| t.kind).collect();
        for i in 0..territories.len() {
            let (kept, aliases): (Vec<Place>, Vec<Place>) =
                (territories[i].links.iter()).partition(|&&p| kinds[p] == TerritoryKind::Normal);
            for a in aliases {
                log::warn!(
                    "{} links to {}, a second picture",
                    territories[i].id,
                    territories[a].id
                );
            }
            territories[i].links = kept;
        }
        let teams: Vec<&tgdata::CampaignTeam> = campaign.teams.iter().collect();
        let sides: Vec<SideRules> = (campaign.kingdoms.iter())
            .map(|k| SideRules {
                id: k.id.clone(),
                name: k.name.clone(),
                capital: k.capital.as_ref().and_then(find),
                team: teams.iter().position(|t| t.kingdoms.contains(&k.id)),
                capital_captures: k.capital_captures,
                shop: k.shop.clone(),
            })
            .collect();
        let player = (sides.iter())
            .position(|s| s.id == campaign.player)
            .ok_or_else(|| format!("{}: no side {}", campaign.id, campaign.player))?;
        let by_id = |id: &Id| sides.iter().position(|s| &s.id == id);
        let mut liberates = vec![None; territories.len()];
        for k in &campaign.kingdoms {
            for t in &k.territories {
                let (Some(place), Some(to)) = (find(&t.id), t.liberates_to.as_ref()) else {
                    continue;
                };
                if liberates[place].is_none() {
                    liberates[place] = by_id(to);
                }
            }
        }
        Ok(Rules {
            id: campaign.id.clone(),
            sides,
            player,
            territories,
            armies: armies
                .iter()
                .map(|(id, a)| (id.clone(), ArmyType::of(a)))
                .collect(),
            divisions: (divisions.iter())
                .map(|(id, d)| {
                    let kind = DivisionType {
                        name: d.name.clone(),
                        damage: d.damage,
                        prerequisites: d.prerequisites.clone(),
                    };
                    (id.clone(), kind)
                })
                .collect(),
            month: campaign.month.clamp(1, 12),
            year: campaign.year,
            attacking_destroy: campaign.attacking_destroy,
            defending_destroy: campaign.defending_destroy,
            liberates,
        })
    }

    /// A territory by id, ignoring case: the first of that id on the map.
    pub fn place(&self, id: &Id) -> Option<Place> {
        self.territories.iter().position(|t| &t.id == id)
    }

    /// The territory `place` stands for: itself, or for a second picture
    /// the territory it's of.
    pub fn stands_for(&self, place: Place) -> Place {
        self.territories[place].stands_for.unwrap_or(place)
    }
}
