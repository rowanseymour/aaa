use super::*;
use tgdata::{CampaignKingdom, CampaignTeam, Link, Shop, StartingTerritory, Territory};

/// The map: a line of territories West - Middle - East - Far, with North
/// off Middle and Isle off Far, Sea that's linked to nothing, and West2, a
/// second picture of West.
const WEST: Place = 0;
const MIDDLE: Place = 1;
const EAST: Place = 2;
const FAR: Place = 3;
const NORTH: Place = 4;
const ISLE: Place = 5;
const WEST2: Place = 7;

/// The sides: Us and our ally Friend against Them.
const US: Side = 0;
const THEM: Side = 1;
const FRIEND: Side = 2;

fn territory(id: &str, kind: TerritoryKind, production: i64, links: &[&str]) -> Territory {
    Territory {
        id: Id::from(id),
        name: id.to_string(),
        object: None,
        location: [0.0; 2],
        bounds: [[0.0; 2]; 2],
        kind,
        production,
        battle_map: None,
        defender_slot: None,
        minimap_alpha: None,
        links: (links.iter())
            .map(|l| Link {
                territory: Id::from(*l),
                attacker_slot: None,
                via: Vec::new(),
            })
            .collect(),
        slots: Vec::new(),
        spacing: 1.5,
    }
}

fn map() -> MetaGameMap {
    use TerritoryKind::*;
    MetaGameMap {
        id: Id::from("world"),
        name: "World".into(),
        size: [10.0, 5.0],
        minimap: None,
        minimap_blend: 0.4,
        territories: vec![
            territory("West", Normal, 10, &["Middle"]),
            territory("Middle", Normal, 3, &["West", "East", "North"]),
            territory("East", Normal, 5, &["Middle", "Far"]),
            territory("Far", Normal, 12, &["East", "Isle"]),
            territory("North", Normal, 2, &["Middle"]),
            territory("Isle", Normal, 1, &["Far"]),
            territory("Sea", Neutral, 0, &[]),
            territory("West2", Alias, 0, &["West"]),
        ],
    }
}

fn army(id: &str, movement: u32, damage: f32, preference: i32, divisions: &[&str]) -> MetaGameArmy {
    MetaGameArmy {
        id: Id::from(id),
        name: id.to_string(),
        icon: None,
        movement,
        damage,
        matching_preference: preference,
        capturable: false,
        upgradable: movement > 0,
        tooltip: String::new(),
        divisions: divisions.iter().map(|d| Id::from(*d)).collect(),
        rts_actor: None,
        rts_water_actor: None,
        stockpile_bonus: Vec::new(),
        water_stockpile_bonus: Vec::new(),
    }
}

fn armies() -> HashMap<Id, MetaGameArmy> {
    let capital = MetaGameArmy {
        capturable: true,
        ..army("capital", 0, 0.0, 200, &[])
    };
    [
        capital,
        army("infantry", 1, 0.05, 100, &["inf"]),
        army("infantry_air", 1, 0.18, 90, &["inf", "air"]),
        army("mobile", 1, 0.13, 80, &["inf", "mob"]),
        army("mobile_air", 1, 0.23, 70, &["inf", "mob", "air"]),
        army("defensive", 0, 0.25, 40, &["inf", "mob", "air"]),
        army("scout", 1, 0.0, 300, &[]),
    ]
    .into_iter()
    .map(|a| (a.id.clone(), a))
    .collect()
}

fn divisions() -> HashMap<Id, MgDivision> {
    let division = |id: &str, needs: &[&str]| MgDivision {
        id: Id::from(id),
        name: id.to_string(),
        icon: None,
        tooltip: String::new(),
        upgrade_tooltip: String::new(),
        damage: 0.0,
        rts_actor: None,
        rts_water_actor: None,
        icon_location: 0,
        technologies: Vec::new(),
        prerequisites: needs.iter().map(|n| Id::from(*n)).collect(),
    };
    [
        division("inf", &[]),
        division("mob", &["inf"]),
        division("air", &[]),
    ]
    .into_iter()
    .map(|d| (d.id.clone(), d))
    .collect()
}

fn shop() -> Shop {
    let priced = |list: &[(&str, i64)]| list.iter().map(|(id, c)| (Id::from(*id), *c)).collect();
    Shop {
        technologies: priced(&[("radar", 30)]),
        armies: priced(&[
            ("infantry", 25),
            ("infantry_air", 100),
            ("mobile", 40),
            ("mobile_air", 125),
        ]),
        divisions: priced(&[("inf", 25), ("mob", 40), ("air", 100)]),
    }
}

fn side(id: &str, capital: &str, territories: &[(&str, Option<&str>, &[&str])]) -> CampaignKingdom {
    CampaignKingdom {
        id: Id::from(id),
        name: id.to_string(),
        nation: None,
        capital: Some(Id::from(capital)),
        color: None,
        sai: None,
        mgai: None,
        win_video: None,
        background_video: None,
        icon: None,
        starting_money: 50,
        stockpile_bonus: Vec::new(),
        water_stockpile_bonus: Vec::new(),
        capital_captures: 2,
        territories: (territories.iter())
            .map(|(t, back, armies)| StartingTerritory {
                id: Id::from(*t),
                liberates_to: back.map(Id::from),
                armies: armies.iter().map(|a| Id::from(*a)).collect(),
            })
            .collect(),
        shop: shop(),
    }
}

/// Us at West with a capital and two infantry, and Middle; Them at Far
/// with their capital and a defensive army, and East with an infantry;
/// Friend at North with a capital alone. Isle starts unowned.
fn campaign() -> Campaign {
    let team = |id: &str, sides: &[&str]| CampaignTeam {
        id: Id::from(id),
        name: id.to_string(),
        kingdoms: sides.iter().map(|s| Id::from(*s)).collect(),
    };
    let definition = DynamicCampaign {
        id: Id::from("test"),
        name: "Test".into(),
        description: String::new(),
        player: Id::from("us"),
        month: 12,
        year: 1941,
        attacking_destroy: Destroy::Weakest,
        defending_destroy: Destroy::Weakest,
        map: Id::from("world"),
        intro: None,
        background: None,
        button: Vec::new(),
        kingdoms: vec![
            side(
                "us",
                "West",
                &[
                    ("west", Some("us"), &["capital", "infantry", "infantry"]),
                    ("Middle", None, &[]),
                ],
            ),
            side(
                "them",
                "Far",
                &[
                    ("Far", Some("them"), &["capital", "defensive"]),
                    ("East", None, &["infantry"]),
                ],
            ),
            side(
                "friend",
                "North",
                &[("North", Some("friend"), &["capital"])],
            ),
        ],
        teams: vec![team("allies", &["us", "friend"]), team("axis", &["them"])],
    };
    Campaign::new(&definition, &map(), &armies(), &divisions(), 7).unwrap()
}

/// Our armies of `kind`, in the order they came.
fn ours(c: &Campaign, kind: &str) -> Vec<ArmyId> {
    (c.armies.iter())
        .filter(|a| a.owner == US && a.kind == Id::from(kind))
        .map(|a| a.id)
        .collect()
}

fn infantry(c: &Campaign) -> ArmyId {
    ours(c, "infantry")[0]
}

/// Ends every side's turn until it's `side`'s.
fn round_to(c: &mut Campaign, side: Side) {
    loop {
        c.end_turn(c.turn).unwrap();
        if c.turn == side {
            return;
        }
    }
}

#[test]
fn sides_start_with_their_territories_armies_and_money() {
    let c = campaign();
    assert_eq!(c.owners[WEST], Some(US));
    assert_eq!(c.owners[EAST], Some(THEM));
    assert_eq!(c.owners[ISLE], None);
    assert_eq!(c.armies_in(WEST).count(), 3);
    assert_eq!(c.sides[US].money, 50);
    assert_eq!((c.turn, c.round), (US, 1));
    assert_eq!(c.rules.liberates[WEST], Some(US));
    assert_eq!(c.rules.stands_for(WEST2), WEST);
}

#[test]
fn rounds_are_months_from_the_start() {
    let mut c = campaign();
    assert_eq!(c.date(), (12, 1941));
    c.round = 2;
    assert_eq!(c.date(), (1, 1942));
    c.round = 14;
    assert_eq!(c.date(), (1, 1943));
}

#[test]
fn turns_go_in_order_and_each_round_pays_income() {
    let mut c = campaign();
    assert_eq!(c.end_turn(THEM), Err(None));
    c.end_turn(US).unwrap();
    assert_eq!((c.turn, c.round), (THEM, 1));
    assert_eq!(c.sides[US].money, 50);
    c.end_turn(THEM).unwrap();
    c.end_turn(FRIEND).unwrap();
    assert_eq!((c.turn, c.round), (US, 2));
    assert_eq!(c.income(US), 13);
    assert_eq!(c.sides[US].money, 63);
    assert_eq!(c.sides[THEM].money, 67);
    let posted = c.take_posted();
    assert_eq!(posted[0], Posted::EndsTurn(US));
}

#[test]
fn an_army_moves_as_far_as_its_movement() {
    let mut c = campaign();
    let id = infantry(&c);
    assert_eq!(c.command(US, id, MIDDLE, None), Ok(Arrival::Friendly));
    assert_eq!(c.army(id).unwrap().at, MIDDLE);
    assert_eq!(c.moves_left(c.army(id).unwrap()), 0);
    // Out of moves from here, so from where it started: North is two away.
    let refused = Err(Some(Refusal::CannotReach(id, NORTH)));
    assert_eq!(c.command(US, id, NORTH, None), refused);
    // Going back gives the move back.
    assert_eq!(c.command(US, id, WEST, None), Ok(Arrival::Friendly));
    assert_eq!(c.moves_left(c.army(id).unwrap()), 1);
    assert!(matches!(
        c.take_posted()[0],
        Posted::Moved { to: MIDDLE, .. }
    ));
}

#[test]
fn an_order_to_a_second_picture_goes_to_its_territory() {
    let mut c = campaign();
    let id = infantry(&c);
    c.command(US, id, MIDDLE, None).unwrap();
    c.command(US, id, WEST2, None).unwrap();
    assert_eq!(c.army(id).unwrap().at, WEST);
}

#[test]
fn orders_are_refused_with_their_reasons() {
    let mut c = campaign();
    let id = infantry(&c);
    let capital = ours(&c, "capital")[0];
    let theirs = c.armies_in(EAST).next().unwrap().id;
    assert_eq!(
        c.command(US, theirs, MIDDLE, None),
        Err(Some(Refusal::NotOwned(theirs, US)))
    );
    assert_eq!(
        c.command(US, capital, MIDDLE, None),
        Err(Some(Refusal::CannotMove(capital)))
    );
    assert_eq!(
        c.command(US, id, FAR, None),
        Err(Some(Refusal::CannotReach(id, FAR)))
    );
    assert_eq!(
        c.command(US, id, MIDDLE, Some(Order::Attack)),
        Err(Some(Refusal::NotEnemy(MIDDLE)))
    );
    c.command(US, id, MIDDLE, None).unwrap();
    c.end_turn(US).unwrap();
    // Not our turn.
    assert_eq!(c.command(US, id, WEST, None), Err(None));
    let refusals = (c.take_posted().into_iter())
        .filter(|p| matches!(p, Posted::Refused(..)))
        .count();
    assert_eq!(refusals, 4);
}

#[test]
fn an_undefended_territory_is_taken_as_the_turn_passes() {
    let mut c = campaign();
    let id = infantry(&c);
    c.command(US, id, MIDDLE, None).unwrap();
    c.end_turn(US).unwrap();
    round_to(&mut c, US);
    c.command(US, id, NORTH, None).unwrap();
    c.end_turn(US).unwrap();
    // North is Friend's: a friendly move. Isle has no owner.
    assert_eq!(c.owners[NORTH], Some(FRIEND));
    let mut c = campaign();
    c.owners[ISLE] = None;
    c.owners[FAR] = Some(US);
    c.armies.retain(|a| a.at != FAR);
    let id = infantry(&c);
    c.relocate(id, FAR);
    assert_eq!(c.command(US, id, ISLE, None), Ok(Arrival::Undefended));
    // Hostile, so no moves left, but it could still go back.
    assert_eq!(c.moves_left(c.army(id).unwrap()), 0);
    assert_eq!(c.owners[ISLE], None);
    c.take_posted();
    c.end_turn(US).unwrap();
    assert_eq!(c.owners[ISLE], Some(US));
    let settled = Posted::Settled {
        attacker: US,
        place: ISLE,
        owner: None,
        capital: false,
        won: true,
    };
    assert!(c.take_posted().contains(&settled));
    assert_eq!(c.sides[US].battles, 0);
}

#[test]
fn a_defended_territory_is_left_pending_and_holds_up_the_turn() {
    let mut c = campaign();
    let [a, b] = ours(&c, "infantry")[..] else {
        panic!()
    };
    c.command(US, a, MIDDLE, None).unwrap();
    c.command(US, b, MIDDLE, None).unwrap();
    c.end_turn(US).unwrap();
    round_to(&mut c, US);
    assert_eq!(c.command(US, a, EAST, None), Ok(Arrival::Defended));
    assert_eq!(c.pending_battle(), Some(EAST));
    assert_eq!(c.end_turn(US), Err(None));
    // More may join, from anywhere.
    assert_eq!(c.command(US, b, EAST, None), Ok(Arrival::Defended));
    // Pulling out leaves nothing pending.
    c.command(US, a, MIDDLE, None).unwrap();
    c.command(US, b, MIDDLE, None).unwrap();
    assert_eq!(c.pending_battle(), None);
    c.end_turn(US).unwrap();
}

#[test]
fn only_the_lone_attacker_of_a_pending_battle_is_redirected() {
    let mut c = campaign();
    // East and North are Them's, both defended, both next to Middle.
    c.owners[NORTH] = Some(THEM);
    c.armies.retain(|a| a.at != NORTH);
    let theirs = c.armies_in(EAST).next().unwrap().kind.clone();
    c.place_army(theirs, THEM, NORTH);
    let [a, b] = ours(&c, "infantry")[..] else {
        panic!()
    };
    c.command(US, a, MIDDLE, None).unwrap();
    c.command(US, b, MIDDLE, None).unwrap();
    c.end_turn(US).unwrap();
    round_to(&mut c, US);
    c.command(US, a, EAST, None).unwrap();
    assert_eq!(
        c.command(US, b, NORTH, None),
        Err(Some(Refusal::PendingElsewhere))
    );
    assert_eq!(c.command(US, a, NORTH, None), Ok(Arrival::Defended));
    assert_eq!(c.pending_battle(), Some(NORTH));
    c.sides[US].battles = 1;
    c.command(US, a, MIDDLE, None).unwrap();
    assert_eq!(
        c.command(US, a, EAST, None),
        Err(Some(Refusal::NoAttacksLeft))
    );
}

#[test]
fn armies_are_bought_into_the_capital() {
    let mut c = campaign();
    let id = c.buy_army(US, &Id::from("infantry")).unwrap();
    let army = c.army(id).unwrap();
    assert_eq!((army.at, army.owner), (WEST, US));
    assert_eq!(c.moves_left(army), 1);
    assert_eq!(c.sides[US].money, 25);
    assert_eq!(
        c.buy_army(US, &Id::from("infantry_air")),
        Err(Some(Refusal::InsufficientMoney))
    );
    // Not in the shop.
    assert_eq!(c.buy_army(US, &Id::from("defensive")), Err(None));
    c.owners[WEST] = Some(THEM);
    assert_eq!(
        c.buy_army(US, &Id::from("infantry")),
        Err(Some(Refusal::NoCapital))
    );
    // Held by an ally, the army is the ally's.
    c.owners[WEST] = Some(FRIEND);
    let id = c.buy_army(US, &Id::from("infantry")).unwrap();
    assert_eq!(c.army(id).unwrap().owner, FRIEND);
}

#[test]
fn a_technology_bought_again_only_costs() {
    let mut c = campaign();
    c.buy_technology(US, &Id::from("radar")).unwrap();
    c.sides[US].money = 100;
    c.buy_technology(US, &Id::from("radar")).unwrap();
    assert_eq!(c.sides[US].money, 70);
    assert_eq!(c.sides[US].technologies, [Id::from("radar")]);
}

#[test]
fn upgrading_takes_the_type_the_divisions_look_like() {
    let mut c = campaign();
    c.sides[US].money = 1000;
    let id = infantry(&c);
    let offered: Vec<Id> = c
        .upgrades(c.army(id).unwrap())
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    assert_eq!(offered, [Id::from("mob"), Id::from("air")]);
    c.upgrade(US, id, &Id::from("air")).unwrap();
    assert_eq!(c.army(id).unwrap().kind, Id::from("infantry_air"));
    c.upgrade(US, id, &Id::from("mob")).unwrap();
    assert_eq!(c.army(id).unwrap().kind, Id::from("mobile_air"));
    assert_eq!(c.sides[US].money, 860);
    // Had already.
    assert_eq!(c.upgrade(US, id, &Id::from("air")), Err(None));
}

#[test]
fn upgrade_all_buys_everything_it_can_take_or_nothing() {
    let mut c = campaign();
    let id = infantry(&c);
    c.sides[US].money = 139;
    assert_eq!(c.upgrade_all(US, id), Err(Some(Refusal::InsufficientMoney)));
    assert_eq!(c.army(id).unwrap().divisions.len(), 1);
    c.sides[US].money = 140;
    c.upgrade_all(US, id).unwrap();
    let army = c.army(id).unwrap();
    assert_eq!(army.divisions.len(), 3);
    assert_eq!(army.kind, Id::from("mobile_air"));
    assert_eq!(c.sides[US].money, 0);
    let upgraded = (c.take_posted().iter())
        .filter(|p| matches!(p, Posted::Upgraded(..)))
        .count();
    assert_eq!(upgraded, 2);
}

#[test]
fn a_lone_capital_is_captured_and_wins_the_campaign() {
    let mut c = campaign();
    c.rules.sides[US].capital_captures = 1;
    c.armies
        .retain(|a| !(a.at == FAR && a.kind == Id::from("defensive")));
    c.owners[EAST] = Some(US);
    c.armies.retain(|a| a.at != EAST);
    let id = infantry(&c);
    c.relocate(id, EAST);
    assert_eq!(c.command(US, id, FAR, None), Ok(Arrival::Undefended));
    c.end_turn(US).unwrap();
    assert_eq!(c.owners[FAR], Some(US));
    let capital = c.armies_in(FAR).find(|a| a.kind == Id::from("capital"));
    assert_eq!(capital.unwrap().owner, US);
    assert_eq!(c.winner, Some(US));
    assert!(c.lost_capital(THEM));
    assert_eq!(c.end_turn(c.turn), Err(None));
}

#[test]
fn a_territory_taken_by_an_ally_is_liberated_to_its_side() {
    let mut c = campaign();
    c.owners[WEST] = Some(THEM);
    c.armies.retain(|a| a.at != WEST);
    c.owners[NORTH] = Some(FRIEND);
    c.turn = FRIEND;
    let scout = c.place_army(Id::from("infantry"), FRIEND, MIDDLE);
    c.owners[MIDDLE] = Some(FRIEND);
    c.command(FRIEND, scout, WEST, None).unwrap();
    c.end_turn(FRIEND).unwrap();
    assert_eq!(c.owners[WEST], Some(US));
}

#[test]
fn a_side_without_its_capital_or_moving_armies_is_passed_over() {
    let mut c = campaign();
    c.owners[NORTH] = Some(THEM);
    c.armies.retain(|a| a.at != NORTH);
    c.end_turn(US).unwrap();
    c.end_turn(THEM).unwrap();
    assert_eq!((c.turn, c.round), (US, 2));
    // Its money still comes.
    assert_eq!(c.sides[FRIEND].money, 50);
}

#[test]
fn defenders_that_lose_are_destroyed_or_retreat() {
    let mut c = campaign();
    // Two scouts, of no strength, hold Middle for Us; Them takes it.
    c.armies.retain(|a| a.at == FAR);
    let first = c.place_army(Id::from("scout"), US, MIDDLE);
    let second = c.place_army(Id::from("scout"), US, MIDDLE);
    c.turn = THEM;
    let theirs = c.place_army(Id::from("infantry"), THEM, EAST);
    assert_eq!(
        c.command(THEM, theirs, MIDDLE, None),
        Ok(Arrival::Undefended)
    );
    c.end_turn(THEM).unwrap();
    assert_eq!(c.owners[MIDDLE], Some(THEM));
    // The weakest, the later on a tie, is destroyed; the other retreats
    // to West, the only linked territory of Ours.
    assert!(c.army(second).is_none());
    assert_eq!(c.army(first).unwrap().at, WEST);
}

#[test]
fn reach_lists_what_an_army_could_be_ordered_to() {
    let c = campaign();
    let army = c.army(infantry(&c)).unwrap();
    assert_eq!(c.reach(army), [MIDDLE]);
}
