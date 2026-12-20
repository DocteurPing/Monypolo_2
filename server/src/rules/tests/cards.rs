use super::*;
use crate::rules::cards::{Card, Effect, CHANCE, COMMUNITY_CHEST};
use shared::maps::map1::MAP1;

/// Seat 0 draws a card with this effect on tile 3. Returns the events after it.
fn draw<const N: usize>(
    tiles: &[(usize, Tile)],
    effect: Effect,
    prepare: impl FnOnce(&mut Game, [Uuid; N]),
) -> (Game, [Uuid; N], Vec<GameEvent>) {
    let (mut game, ids) = game(tiles);
    game.board[3] = Tile::Chance;
    let text = "Card";
    game.decks.chance.push_back(Card { text, effect });
    prepare(&mut game, ids);
    let events = game.roll(ids[0], (1, 2)).unwrap();
    assert_eq!(
        events[2],
        GameEvent::CardDrawn {
            player: ids[0],
            deck: CardDeck::Chance,
            text: text.to_owned()
        }
    );
    (game, ids, events[3..].to_vec())
}

#[test]
fn cards_give_and_take_money() {
    let (game, [a, _b], events) = draw(&[], Effect::Receive(50), |_, _| {});
    assert_eq!(game.players[0].money, 1550);
    let (player, amount) = (a, 50);
    assert_eq!(events[0], GameEvent::PrizeReceived { player, amount });

    let (game, [a, _b], events) = draw(&[], Effect::Pay(50), |_, _| {});
    assert_eq!(game.players[0].money, 1450);
    let (player, amount) = (a, 50);
    assert_eq!(events[0], GameEvent::FinePaid { player, amount });
}

#[test]
fn a_gift_never_costs_more_than_the_player_has() {
    let effect = Effect::ReceiveFromEveryone(10);
    let (game, _, events) = draw::<4>(&[], effect, |game, _| {
        game.players[2].money = 4;
        game.players[3].money = 0;
    });
    let money: Vec<_> = game.players.iter().map(|p| p.money).collect();
    assert_eq!(money, [1514, 1490, 0, 0]);
    let gifts = events
        .iter()
        .filter(|e| matches!(e, GameEvent::GiftPaid { .. }));
    assert_eq!(gifts.count(), 2);
}

#[test]
fn repairs_depend_on_the_buildings() {
    let effect = Effect::PayPerBuilding {
        house: 25,
        hotel: 100,
    };
    let tiles = [6, 8, 9].map(|position| (position, street(100, 10)));
    let (game, _, _) = draw::<2>(&tiles, effect, |game, [a, b]| {
        own(game, a, &[6, 8]);
        own(game, b, &[9]);
        game.board[6].set_houses(5);
        game.board[8].set_houses(4);
        game.board[9].set_houses(3);
    });
    assert_eq!(game.players[0].money, 1500 - 100 - 4 * 25);
}

#[test]
fn cards_move_the_player_over_go_and_the_tile_counts() {
    let tiles = [(0, Tile::Go { amount: 200 }), (1, Tile::Tax { price: 30 })];
    let (game, _, _) = draw::<2>(&tiles, Effect::MoveTo(1), |_, _| {});
    assert_eq!(game.players[0].position, 1);
    assert_eq!(game.players[0].money, 1500 + 200 - 30);
}

#[test]
fn going_back_does_not_pay_for_go() {
    let tiles = [(0, Tile::Go { amount: 200 })];
    let (game, _, _) = draw::<2>(&tiles, Effect::MoveBack(3), |_, _| {});
    assert_eq!((game.players[0].position, game.players[0].money), (0, 1500));
    let (game, _, _) = draw::<2>(&tiles, Effect::MoveBack(5), |_, _| {});
    assert_eq!(
        (game.players[0].position, game.players[0].money),
        (38, 1500)
    );
}

#[test]
fn a_card_can_lead_to_an_offer() {
    let (game, [a, _b], events) = draw(&[(8, street(100, 10))], Effect::MoveTo(8), |_, _| {});
    let (player, position) = (a, 8);
    assert_eq!(
        events.last(),
        Some(&GameEvent::BuyOffered { player, position })
    );
    assert_eq!(game.phase, Phase::AwaitingBuyDecision);
}

#[test]
fn the_next_railroad_charges_double_and_the_next_utility_ten_times_the_dice() {
    let tiles = [(5, railroad()), (12, utility())];
    let own_both = |game: &mut Game, [_, b]: [Uuid; 2]| own(game, b, &[5, 12]);
    let (game, _, _) = draw(&tiles, Effect::NextRailroad, own_both);
    assert_eq!((game.players[0].position, game.players[0].money), (5, 1450));
    let (game, _, _) = draw(&tiles, Effect::NextUtility, own_both);
    assert_eq!(
        (game.players[0].position, game.players[0].money),
        (12, 1470)
    );
    // Unless it is mortgaged.
    let (game, _, _) = draw(&tiles, Effect::NextRailroad, |game, ids| {
        own_both(game, ids);
        game.board[5].deed_mut().unwrap().is_mortgaged = true;
    });
    assert_eq!(game.players[0].money, 1500);
}

#[test]
fn a_card_can_lead_to_jail() {
    let (game, [_a, b], events) = draw(&[(10, Tile::Jail)], Effect::GoToJail, |_, _| {});
    assert_eq!(game.players[0].position, 10);
    assert_eq!(game.players[0].jail_turns, 3);
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
}

#[test]
fn a_jail_card_is_kept_until_it_is_used() {
    let (mut game, [a, b], _) = draw(&[(10, Tile::Jail)], Effect::LeaveJail, |_, _| {});
    assert_eq!(game.players[0].jail_cards, [CardDeck::Chance]);
    assert!(game.decks.chance.is_empty());
    game.roll(b, (2, 5)).unwrap();
    assert_eq!(game.use_jail_card(a), Err(Rejection::NotInJail));
    game.players[0].jail_turns = 3;
    let player = a;
    assert_eq!(
        game.use_jail_card(a).unwrap(),
        [
            GameEvent::JailCardUsed { player },
            GameEvent::FreedFromJail { player },
        ]
    );
    assert_eq!(game.decks.chance.len(), 1);
    game.players[0].jail_turns = 3;
    assert_eq!(game.use_jail_card(a), Err(Rejection::NoJailCard));
}

#[test]
fn cards_go_to_the_bottom_of_the_deck() {
    let (mut game, [a, b]) = game(&[(3, Tile::CommunityChest)]);
    for amount in [1, 2] {
        let (text, effect) = ("Card", Effect::Receive(amount));
        game.decks.community_chest.push_back(Card { text, effect });
    }
    for player in [a, b] {
        game.roll(player, (1, 2)).unwrap();
    }
    assert_eq!((game.players[0].money, game.players[1].money), (1501, 1502));
    game.players[0].position = 0;
    game.roll(a, (1, 2)).unwrap();
    assert_eq!(game.players[0].money, 1502);
}

#[test]
fn cards_lead_where_they_say() {
    for card in CHANCE.iter().chain(&COMMUNITY_CHEST) {
        let Effect::MoveTo(position) = card.effect else {
            continue;
        };
        match &MAP1[position] {
            Tile::Property { name, .. } => assert!(card.text.contains(name.as_str())),
            Tile::Go { .. } => assert!(card.text.contains("GO")),
            Tile::Railroad { .. } => assert!(card.text.contains("railroad")),
            tile => panic!("{:?} leads to {tile:?}", card.text),
        }
    }
}

#[test]
fn cards_name_the_right_amounts() {
    for card in CHANCE.iter().chain(&COMMUNITY_CHEST) {
        let amounts = match card.effect {
            Effect::Receive(amount) | Effect::ReceiveFromEveryone(amount) => vec![amount],
            Effect::Pay(amount) => vec![amount],
            Effect::PayPerBuilding { house, hotel } => vec![house, hotel],
            _ => vec![],
        };
        for amount in amounts {
            let amount = format!("${amount}");
            let mut words = card.text.split([' ', '.']);
            assert!(words.any(|word| word == amount), "{}", card.text);
        }
    }
}
