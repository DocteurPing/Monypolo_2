use super::*;
use shared::protocol::TradeItems;

fn items(money: u32, tiles: &[usize], jail_cards: u8) -> TradeItems {
    TradeItems {
        money,
        tiles: tiles.to_vec(),
        jail_cards,
    }
}

/// Seat 0 owns 6, and seat 1 owns 8 and 15.
fn trading_game<const N: usize>(tiles: &[(usize, Tile)]) -> (Game, [Uuid; N]) {
    let mut all = vec![(6, street(100, 10)), (8, street(100, 10)), (15, railroad())];
    all.extend_from_slice(tiles);
    let (mut game, ids) = game(&all);
    own(&mut game, ids[0], &[6]);
    own(&mut game, ids[1], &[8, 15]);
    (game, ids)
}

fn trade_id(game: &Game) -> u32 {
    game.trade.as_ref().unwrap().id
}

#[test]
fn an_accepted_trade_moves_everything() {
    let (mut game, [a, b]) = trading_game(&[]);
    game.players[1].jail_cards = vec![CardDeck::Chance, CardDeck::CommunityChest];
    let (give, take) = (items(100, &[6], 0), items(0, &[8, 15], 1));
    game.offer_trade(a, b, give, take).unwrap();
    let trade = game.trade.clone().unwrap();
    let events = game.answer_trade(b, trade.id, true).unwrap();
    assert_eq!(events, [GameEvent::TradeDone { trade }]);
    assert_eq!(game.board[6].owner(), Some(b));
    assert_eq!(game.board[8].owner(), Some(a));
    assert_eq!(game.board[15].owner(), Some(a));
    assert_eq!((game.players[0].money, game.players[1].money), (1400, 1600));
    assert_eq!(game.players[0].jail_cards.len(), 1);
    assert_eq!(game.players[1].jail_cards.len(), 1);
    // It is still the same turn.
    assert!(game.roll(a, (1, 1)).is_ok());
}

#[test]
fn a_declined_trade_changes_nothing() {
    let (mut game, [a, b]) = trading_game(&[]);
    game.offer_trade(a, b, items(100, &[], 0), items(0, &[8], 0))
        .unwrap();
    let id = trade_id(&game);
    assert_eq!(game.answer_trade(a, id, true), Err(Rejection::NoSuchTrade));
    assert!(matches!(
        game.answer_trade(b, id, false).unwrap()[..],
        [GameEvent::TradeDeclined { .. }]
    ));
    assert_eq!(game.answer_trade(b, id, true), Err(Rejection::NoSuchTrade));
    assert_eq!(game.board[8].owner(), Some(b));
}

#[test]
fn nobody_can_trade_what_they_do_not_have() {
    let (mut game, [a, b]) = trading_game(&[]);
    let nothing = || items(0, &[], 0);
    for (give, take) in [
        (nothing(), nothing()),
        (items(1501, &[], 0), nothing()),
        (nothing(), items(1501, &[], 0)),
        (items(0, &[8], 0), nothing()),
        (items(0, &[6, 6], 0), nothing()),
        (items(0, &[99], 0), nothing()),
        (items(0, &[0], 0), nothing()),
        (items(0, &[], 1), nothing()),
        (nothing(), items(0, &[6], 0)),
        // Nothing for something is no trade, even if it is possible.
        (items(10, &[], 0), nothing()),
        (items(0, &[6], 0), nothing()),
        (nothing(), items(10, &[], 0)),
        (nothing(), items(0, &[8], 0)),
    ] {
        let result = game.offer_trade(a, b, give.clone(), take.clone());
        assert_eq!(result, Err(Rejection::InvalidTrade), "{give:?} {take:?}");
    }
    let money = || items(10, &[], 0);
    assert_eq!(
        game.offer_trade(a, a, money(), money()),
        Err(Rejection::InvalidTrade)
    );
    let nobody = Uuid::new_v4();
    assert_eq!(
        game.offer_trade(a, nobody, money(), money()),
        Err(Rejection::InvalidTrade)
    );
    assert_eq!(
        game.offer_trade(b, a, money(), money()),
        Err(Rejection::NotYourTurn)
    );
}

#[test]
fn sets_with_houses_cannot_be_traded() {
    let (mut game, [a, b]) = trading_game(&[]);
    game.board[FAR_AWAY] = Tile::FreeParking;
    own(&mut game, a, &[6, 8, FAR_AWAY]);
    game.build(a, 8).unwrap();
    let result = game.offer_trade(a, b, items(0, &[6], 0), items(10, &[], 0));
    assert_eq!(result, Err(Rejection::InvalidTrade));
}

#[test]
fn an_offer_is_withdrawn_once_the_player_has_spent_it() {
    type Spend = fn(&mut Game, Uuid) -> Result<Vec<GameEvent>, Rejection>;
    // Something small in return, which is always possible.
    let (a_dollar, jail_card) = (items(1, &[], 0), items(0, &[], 1));
    let ways: [(&str, TradeItems, Spend); 4] = [
        ("the fine", items(1451, &[], 0), Game::pay_jail_fine),
        ("the card", jail_card, Game::use_jail_card),
        ("a house", items(0, &[6], 0), |game, player| {
            game.build(player, 8)
        }),
        ("a mortgage", items(1451, &[], 0), |game, player| {
            game.lift_mortgage(player, 15)
        }),
    ];
    for (name, give, spend) in ways {
        let (mut game, [a, b]) = trading_game(&[]);
        own(&mut game, a, &[6, 8, 15, FAR_AWAY]);
        game.board[15].deed_mut().unwrap().is_mortgaged = true;
        game.players[0].jail_cards = vec![CardDeck::Chance];
        game.players[0].jail_turns = 3;

        // Something else is still possible afterwards.
        let mut other = game.clone();
        other
            .offer_trade(a, b, items(10, &[], 0), a_dollar.clone())
            .unwrap();
        spend(&mut other, a).unwrap();
        assert!(other.trade.is_some(), "{name}");

        game.offer_trade(a, b, give, a_dollar.clone()).unwrap();
        let id = trade_id(&game);
        spend(&mut game, a).unwrap();
        assert_eq!(game.trade, None, "{name}");
        let answer = game.answer_trade(b, id, true);
        assert_eq!(answer, Err(Rejection::NoSuchTrade), "{name}");
    }
}

#[test]
fn an_old_offer_cannot_be_accepted_by_mistake() {
    let (mut game, [a, b]) = trading_game(&[]);
    game.offer_trade(a, b, items(100, &[], 0), items(0, &[8], 0))
        .unwrap();
    let old = trade_id(&game);
    game.offer_trade(a, b, items(1, &[], 0), items(0, &[8], 0))
        .unwrap();
    assert_eq!(game.answer_trade(b, old, true), Err(Rejection::NoSuchTrade));
    assert_eq!(game.withdraw_trade(b), Err(Rejection::NoSuchTrade));
    let trade = game.trade.clone().unwrap();
    let withdrawn = GameEvent::TradeWithdrawn { trade };
    assert_eq!(game.withdraw_trade(a), Ok(vec![withdrawn]));
    assert_eq!(game.trade, None);
}

#[test]
fn everyone_learns_that_an_offer_ended_without_an_answer() {
    let (mut game, [a, b]) = trading_game(&[]);
    let offer = |game: &mut Game| {
        game.offer_trade(a, b, items(10, &[], 0), items(0, &[8], 0))
            .unwrap();
        GameEvent::TradeWithdrawn {
            trade: game.trade.clone().unwrap(),
        }
    };
    let withdrawn = offer(&mut game);
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(events.first(), Some(&withdrawn), "the turn went on");

    // Spending the money that was offered.
    let (mut game, [a, b]) = trading_game(&[]);
    own(&mut game, a, &[6, 8, FAR_AWAY]);
    game.players[0].money = 60;
    game.offer_trade(a, b, items(60, &[], 0), items(1, &[], 0))
        .unwrap();
    let trade = game.trade.clone().unwrap();
    let events = game.build(a, 6).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TradeWithdrawn { trade }));
}

#[test]
fn offers_are_limited_and_end_with_the_turn() {
    let (mut game, [a, b]) = trading_game(&[]);
    let offer =
        |game: &mut Game, from, to| game.offer_trade(from, to, items(10, &[], 0), items(1, &[], 0));
    for _ in 0..3 {
        offer(&mut game, a, b).unwrap();
    }
    assert_eq!(game.trades_left(), 0);
    assert_eq!(offer(&mut game, a, b), Err(Rejection::TooManyTrades));
    game.roll(a, (1, 2)).unwrap();
    assert_eq!((&game.trade, game.trades_left()), (&None, 3));
    assert!(offer(&mut game, b, a).is_ok());
}

#[test]
fn a_trade_ends_when_one_side_leaves() {
    let (mut game, [a, b, _c]) = trading_game(&[]);
    game.offer_trade(a, b, items(10, &[], 0), items(1, &[], 0))
        .unwrap();
    game.leave(b);
    assert_eq!(game.trade, None);
}

#[test]
fn a_trade_can_pay_a_debt_but_not_dodge_it() {
    let (mut game, [a, b, c]) = trading_game(&[(3, Tile::Tax { price: 60 })]);
    game.players[0].money = 20;
    game.roll(a, (1, 2)).unwrap();
    assert!(matches!(
        game.phase,
        Phase::AwaitingPayment { amount: 60, .. }
    ));
    let dodge = game.offer_trade(a, c, items(0, &[6], 0), items(1, &[], 0));
    assert_eq!(dodge, Err(Rejection::TradeLeavesDebt));
    game.offer_trade(a, b, items(0, &[6], 0), items(90, &[], 0))
        .unwrap();
    let id = trade_id(&game);
    let events = game.answer_trade(b, id, true).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.players[0].money, 50);
}

#[test]
fn nothing_is_left_open_when_the_game_ends() {
    let (mut game, [a, b, c]) = trading_game(&[(3, Tile::Tax { price: 60 })]);
    game.players[0].money = 20;
    game.roll(a, (1, 2)).unwrap();
    game.offer_trade(a, c, items(0, &[6], 0), items(90, &[], 0))
        .unwrap();
    game.leave(b);
    game.leave(c);
    assert_eq!(game.phase, Phase::Over { winner: a });
    assert_eq!((&game.bill, &game.trade), (&None, &None));
}
