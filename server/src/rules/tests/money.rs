use super::*;

/// Seat 0 owns a full set on 6 and 8, and a railroad on 15.
fn owner_game<const N: usize>(tiles: &[(usize, Tile)]) -> (Game, [Uuid; N]) {
    let mut all = vec![(6, street(100, 10)), (8, street(100, 10)), (15, railroad())];
    all.extend_from_slice(tiles);
    let (mut game, ids) = game(&all);
    game.board[FAR_AWAY] = Tile::FreeParking;
    own(&mut game, ids[0], &[6, 8, 15]);
    (game, ids)
}

fn money(game: &Game) -> Vec<u32> {
    game.players.iter().map(|player| player.money).collect()
}

#[test]
fn houses_are_built_and_raise_the_rent() {
    let (mut game, [a, b]) = owner_game(&[]);
    assert_eq!(
        game.build(a, 6).unwrap(),
        [GameEvent::HouseBuilt {
            player: a,
            position: 6,
            houses: 1,
            cost: 50
        }]
    );
    assert_eq!(game.build(a, 6), Err(Rejection::BuildEvenly));
    game.build(a, 8).unwrap();
    assert_eq!(money(&game), [1400, 1500]);
    assert_eq!(game.build(b, 6), Err(Rejection::NotYourTurn));

    game.roll(a, (1, 2)).unwrap();
    game.roll(b, (2, 4)).unwrap();
    assert_eq!(money(&game), [1450, 1450]);
}

#[test]
fn houses_have_to_be_affordable() {
    let (mut game, [a, _b]) = owner_game(&[]);
    game.players[0].money = 49;
    assert_eq!(game.build(a, 6), Err(Rejection::CannotAfford));
    assert_eq!(game.board[6].houses(), 0);
}

#[test]
fn houses_are_sold_for_half() {
    let (mut game, [a, _b]) = owner_game(&[]);
    game.build(a, 6).unwrap();
    assert_eq!(
        game.sell_house(a, 6).unwrap(),
        [GameEvent::HousesSold {
            player: a,
            position: 6,
            houses: 0,
            amount: 25
        }]
    );
    assert_eq!(money(&game), [1475, 1500]);
}

#[test]
fn mortgaged_tiles_bring_money_but_no_rent() {
    let (mut game, [a, b]) = owner_game(&[]);
    game.mortgage(a, 6).unwrap();
    assert_eq!(money(&game), [1550, 1500]);
    game.roll(a, (1, 2)).unwrap();
    game.roll(b, (2, 4)).unwrap();
    assert_eq!(money(&game), [1550, 1500]);
    assert_eq!(
        game.lift_mortgage(a, 6).unwrap(),
        [GameEvent::MortgageLifted {
            player: a,
            position: 6,
            cost: 55
        }]
    );
    assert_eq!(money(&game), [1495, 1500]);
    assert!(!game.board[6].is_mortgaged());
}

#[test]
fn a_debt_waits_until_enough_money_was_raised() {
    let (mut game, [a, b]) = owner_game(&[(3, street(400, 120))]);
    game.board[3].set_owner(Some(b));
    game.players[0].money = 10;
    let due = GameEvent::PaymentDue {
        player: a,
        amount: 120,
        creditor: Some(b),
    };
    // The street on 3 breaks up the set.
    assert_eq!(game.roll(a, (1, 2)).unwrap().last(), Some(&due));
    assert_eq!(game.roll(a, (1, 2)), Err(Rejection::NotNow));
    assert_eq!(game.build(a, 6), Err(Rejection::NotNow));
    assert_eq!(game.lift_mortgage(a, 6), Err(Rejection::NotNow));

    let events = game.mortgage(a, 6).unwrap();
    assert_eq!(events.len(), 1, "60 is not enough");
    let events = game.mortgage(a, 15).unwrap();
    assert_eq!(
        events[1..],
        [
            GameEvent::RentPaid {
                player: a,
                owner: b,
                amount: 120
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(money(&game), [40, 1620]);
}

#[test]
fn a_double_still_gives_another_turn_after_a_debt() {
    let (mut game, [a, _b]) = owner_game(&[(4, Tile::Tax { price: 80 })]);
    game.players[0].money = 0;
    game.roll(a, (2, 2)).unwrap();
    let events = game.mortgage(a, 15).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: a }));
}

#[test]
fn whoever_takes_too_long_to_pay_keeps_their_houses_if_possible() {
    let (mut game, [a, b]) = owner_game(&[(3, Tile::Tax { price: 120 })]);
    game.build(a, 6).unwrap();
    game.players[0].money = 0;
    game.roll(a, (1, 2)).unwrap();
    let events = game.time_out((1, 2)).unwrap();
    assert_eq!(
        events,
        [
            GameEvent::TurnTimedOut { player: a },
            GameEvent::TileMortgaged {
                player: a,
                position: 15,
                amount: 100
            },
            GameEvent::HousesSold {
                player: a,
                position: 6,
                houses: 0,
                amount: 25
            },
            GameEvent::TaxPaid {
                player: a,
                amount: 120
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(money(&game)[0], 5);
}

#[test]
fn a_debt_that_cannot_be_raised_ends_the_game_for_the_player() {
    let (mut game, [a, b, _c]) = owner_game(&[(3, railroad())]);
    game.board[3] = Tile::Railroad {
        name: "Railroad".to_owned(),
        deed: Deed::new(200),
        rents: [1000; 4],
    };
    game.board[3].set_owner(Some(b));
    game.build(a, 6).unwrap();
    game.mortgage(a, 15).unwrap();
    game.players[0].money = 10;
    let events = game.roll(a, (1, 2)).unwrap();
    assert!(events.contains(&GameEvent::RentPaid {
        player: a,
        owner: b,
        amount: 35
    }));
    assert_eq!(money(&game)[..2], [0, 1535]);
    // The new owner gets the tiles as they are, but the houses were sold.
    assert_eq!(game.board[6].owner(), Some(b));
    assert_eq!(game.board[6].houses(), 0);
    assert!(game.board[15].is_mortgaged());
}

#[test]
fn a_debt_to_someone_who_leaves_goes_to_the_bank() {
    let (mut game, [a, b, c]) = owner_game(&[(3, street(400, 120))]);
    own(&mut game, b, &[3]);
    game.players[0].money = 100;
    game.roll(a, (1, 2)).unwrap();
    game.leave(b);
    let creditor = None;
    let amount = 120;
    assert_eq!(game.phase, Phase::AwaitingPayment { amount, creditor });
    let events = game.mortgage(a, 6).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: c }));
    assert_eq!(money(&game), [30, 0, 1500]);
}

#[test]
fn leaving_with_a_debt_passes_the_turn() {
    let (mut game, [a, b, _c]) = owner_game(&[(3, Tile::Tax { price: 80 })]);
    game.build(a, 6).unwrap();
    game.players[0].money = 0;
    game.roll(a, (1, 2)).unwrap();
    let events = game.leave(a);
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.bill, None);
    assert_eq!(game.board[6].houses(), 0);
}
