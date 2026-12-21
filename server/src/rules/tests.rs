use super::*;
use shared::board::{Deed, Group};

mod auction;
mod cards;
mod money;
mod random;
mod trade;

/// A street of the same color as all others, where nobody ever lands.
const FAR_AWAY: usize = 33;

/// A game on an otherwise empty 40-tile board, with `tiles` placed on it.
/// Seat 0 plays first.
fn game<const N: usize>(tiles: &[(usize, Tile)]) -> (Game, [Uuid; N]) {
    let ids = std::array::from_fn(|_| Uuid::new_v4());
    let mut board = vec![Tile::FreeParking; 40];
    // Keeps the other streets from being a full set.
    board[FAR_AWAY] = street(100, 10);
    for (position, tile) in tiles {
        board[*position] = tile.clone();
    }
    (Game::new(&ids, board, Decks::default(), 0), ids)
}

fn street(price: u32, rent: u32) -> Tile {
    Tile::Property {
        name: "Street".to_owned(),
        group: Group::Brown,
        deed: Deed::new(price),
        house_cost: 50,
        rents: [1, 5, 15, 45, 80, 125].map(|times| times * rent),
        houses: 0,
    }
}

fn railroad() -> Tile {
    Tile::Railroad {
        name: "Railroad".to_owned(),
        deed: Deed::new(200),
        rents: [25, 50, 100, 200],
    }
}

fn utility() -> Tile {
    Tile::Utility {
        name: "Utility".to_owned(),
        deed: Deed::new(150),
    }
}

fn own(game: &mut Game, owner: Uuid, positions: &[usize]) {
    for &position in positions {
        game.board[position].set_owner(Some(owner));
    }
}

#[test]
fn rolling_moves_the_player_and_passes_the_turn() {
    let (mut game, [a, b]) = game(&[]);
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(
        events,
        [
            GameEvent::DiceRolled {
                player: a,
                dice: (1, 2)
            },
            GameEvent::Moved {
                player: a,
                position: 3
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
}

#[test]
fn only_the_current_player_can_act() {
    let (mut game, [a, b]) = game(&[(3, street(100, 10))]);
    assert_eq!(game.roll(b, (1, 2)), Err(Rejection::NotYourTurn));
    game.roll(a, (1, 2)).unwrap();
    assert_eq!(game.buy(b), Err(Rejection::NotYourTurn));
    assert_eq!(game.decline(b), Err(Rejection::NotYourTurn));
}

#[test]
fn buying_is_only_possible_after_an_offer() {
    let (mut game, [a, _b]) = game(&[(0, street(100, 10))]);
    assert_eq!(game.buy(a), Err(Rejection::NotNow));
    assert_eq!(game.decline(a), Err(Rejection::NotNow));
    assert_eq!(game.players[0].money, 1500);
}

#[test]
fn a_player_cannot_reroll_instead_of_answering_an_offer() {
    let (mut game, [a, _b]) = game(&[(3, street(100, 10))]);
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(
        events.last(),
        Some(&GameEvent::BuyOffered {
            player: a,
            position: 3
        })
    );
    assert_eq!(game.roll(a, (1, 2)), Err(Rejection::NotNow));
    assert_eq!(game.players[0].position, 3);
}

#[test]
fn buying_charges_the_price_and_passes_the_turn() {
    let (mut game, [a, b]) = game(&[(3, street(100, 10))]);
    game.roll(a, (1, 2)).unwrap();
    assert_eq!(
        game.buy(a).unwrap(),
        [
            GameEvent::PropertyBought {
                player: a,
                position: 3
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(game.players[0].money, 1400);
    assert_eq!(game.board[3].owner(), Some(a));
}

#[test]
fn declining_starts_an_auction() {
    let (mut game, [a, _b]) = game(&[(3, street(100, 10))]);
    game.roll(a, (1, 2)).unwrap();
    assert_eq!(
        game.decline(a).unwrap(),
        [
            GameEvent::BuyDeclined {
                player: a,
                position: 3
            },
            GameEvent::AuctionStarted { position: 3 },
        ]
    );
    assert_eq!(game.players[0].money, 1500);
    assert_eq!(game.board[3].owner(), None);
}

#[test]
fn tiles_are_offered_to_those_who_can_raise_the_price() {
    let (mut game, [a, _b]) = game(&[(3, street(100, 10)), (20, railroad())]);
    own(&mut game, a, &[20]);
    game.players[0].money = 10;
    let events = game.roll(a, (1, 2)).unwrap();
    let (player, position) = (a, 3);
    assert_eq!(
        events.last(),
        Some(&GameEvent::BuyOffered { player, position })
    );
    assert_eq!(game.buy(a), Err(Rejection::CannotAfford));
    game.mortgage(a, 20).unwrap();
    game.buy(a).unwrap();
    assert_eq!(game.board[3].owner(), Some(a));
    assert_eq!(game.players[0].money, 10);
}

#[test]
fn tiles_are_auctioned_right_away_to_those_who_cannot() {
    let (mut game, [a, _b]) = game(&[(3, street(100, 10))]);
    game.players[0].money = 99;
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(
        events.last(),
        Some(&GameEvent::AuctionStarted { position: 3 })
    );
}

#[test]
fn landing_on_your_own_tile_does_nothing() {
    let (mut game, [a, b]) = game(&[(3, street(100, 10))]);
    own(&mut game, a, &[3]);
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.players[0].money, 1500);
}

#[test]
fn rent_goes_from_the_player_to_the_owner() {
    let (mut game, [a, b]) = game(&[(3, street(100, 10))]);
    own(&mut game, b, &[3]);
    let events = game.roll(a, (1, 2)).unwrap();
    assert!(events.contains(&GameEvent::RentPaid {
        player: a,
        owner: b,
        amount: 10
    }));
    assert_eq!((game.players[0].money, game.players[1].money), (1490, 1510));
}

#[test]
fn railroad_rent_depends_on_how_many_the_owner_has() {
    let positions = [3, 15, 25, 35];
    for (owned, rent) in [(1, 25), (2, 50), (3, 100), (4, 200)] {
        let (mut game, [a, b]) = game(&positions.map(|p| (p, railroad())));
        own(&mut game, b, &positions[..owned]);
        game.roll(a, (1, 2)).unwrap();
        assert_eq!(1500 - game.players[0].money, rent, "{owned} railroads");
    }
}

#[test]
fn utility_rent_depends_on_the_dice_and_how_many_the_owner_has() {
    for (owned, rent) in [(&[3][..], 12), (&[3, 28][..], 30)] {
        let (mut game, [a, b]) = game(&[(3, utility()), (28, utility())]);
        own(&mut game, b, owned);
        game.roll(a, (1, 2)).unwrap();
        assert_eq!(1500 - game.players[0].money, rent);
    }
}

#[test]
fn go_pays_once_whether_passed_or_landed_on() {
    for (start, landing) in [(39, 2), (37, 0)] {
        let (mut game, [a, _b]) = game(&[(0, Tile::Go { amount: 200 })]);
        game.players[0].position = start;
        game.roll(a, (1, 2)).unwrap();
        assert_eq!(game.players[0].position, landing);
        assert_eq!(game.players[0].money, 1700);
    }
}

#[test]
fn leaving_go_does_not_pay() {
    let (mut game, [a, _b]) = game(&[(0, Tile::Go { amount: 200 })]);
    game.roll(a, (1, 2)).unwrap();
    assert_eq!(game.players[0].money, 1500);
}

#[test]
fn a_double_gives_another_turn() {
    let (mut game, [a, b]) = game(&[]);
    let events = game.roll(a, (2, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: a }));
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
}

#[test]
fn a_double_still_gives_another_turn_after_an_offer() {
    let (mut game, [a, _b]) = game(&[(4, street(100, 10))]);
    game.roll(a, (2, 2)).unwrap();
    let events = game.buy(a).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: a }));
}

#[test]
fn three_doubles_in_a_row_lead_to_jail() {
    let (mut game, [a, b]) = game(&[(10, Tile::Jail)]);
    game.roll(a, (1, 1)).unwrap();
    game.roll(a, (1, 1)).unwrap();
    assert_eq!(
        game.roll(a, (1, 1)).unwrap(),
        [
            GameEvent::DiceRolled {
                player: a,
                dice: (1, 1)
            },
            GameEvent::SentToJail { player: a },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(game.players[0].position, 10);
}

#[test]
fn doubles_are_counted_per_turn() {
    let (mut game, [a, b]) = game(&[(39, Tile::Jail)]);
    for _ in 0..3 {
        game.roll(a, (1, 1)).unwrap();
        game.roll(a, (1, 2)).unwrap();
        game.roll(b, (1, 2)).unwrap();
    }
    assert_eq!(game.players[0].jail_turns, 0);
}

#[test]
fn go_to_jail_ends_the_turn_even_on_a_double() {
    let (mut game, [a, b]) = game(&[
        (0, Tile::Go { amount: 200 }),
        (10, Tile::Jail),
        (30, Tile::GoToJail),
    ]);
    game.players[0].position = 26;
    let events = game.roll(a, (2, 2)).unwrap();
    assert!(events.contains(&GameEvent::SentToJail { player: a }));
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.players[0].position, 10);
    assert_eq!(game.players[0].money, 1500, "jail is not a trip past GO");
}

#[test]
fn the_third_failed_roll_in_jail_has_to_be_paid_for() {
    let (mut game, [a, b]) = game(&[(10, Tile::Jail)]);
    game.players[0].position = 10;
    game.players[0].jail_turns = 3;
    for _ in 1..=2 {
        let events = game.roll(a, (1, 2)).unwrap();
        assert_eq!(
            events,
            [
                GameEvent::DiceRolled {
                    player: a,
                    dice: (1, 2)
                },
                GameEvent::TurnStarted { player: b },
            ]
        );
        assert_eq!(game.players[0].position, 10);
        game.roll(b, (1, 2)).unwrap();
    }
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(
        events[1..],
        [
            GameEvent::FreedFromJail { player: a },
            GameEvent::FinePaid {
                player: a,
                amount: 50
            },
            GameEvent::Moved {
                player: a,
                position: 13
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(game.players[0].money, 1450);
}

#[test]
fn a_player_who_has_to_raise_the_jail_fine_moves_afterwards() {
    let (mut game, [a, b]) = game(&[
        (10, Tile::Jail),
        (13, Tile::Tax { price: 20 }),
        (20, railroad()),
    ]);
    own(&mut game, a, &[20]);
    game.players[0].position = 10;
    game.players[0].jail_turns = 1;
    game.players[0].money = 0;
    let events = game.roll(a, (1, 2)).unwrap();
    assert!(matches!(
        events.last(),
        Some(GameEvent::PaymentDue { amount: 50, .. })
    ));
    assert_eq!(game.players[0].position, 10);
    let events = game.mortgage(a, 20).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.players[0].position, 13);
    assert_eq!(game.players[0].money, 100 - 50 - 20);
}

#[test]
fn nobody_moves_after_going_bankrupt_over_the_jail_fine() {
    let (mut game, [a, b, _c]) = game(&[(10, Tile::Jail)]);
    game.players[0].position = 10;
    game.players[0].jail_turns = 1;
    game.players[0].money = 49;
    let events = game.roll(a, (1, 2)).unwrap();
    assert!(events.contains(&GameEvent::WentBankrupt {
        player: a,
        creditor: None
    }));
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.players[0].position, 10);
}

#[test]
fn leaving_jail_can_be_paid_for_before_rolling() {
    let (mut game, [a, b]) = game(&[(10, Tile::Jail)]);
    assert_eq!(game.pay_jail_fine(a), Err(Rejection::NotInJail));
    game.players[0].position = 10;
    game.players[0].jail_turns = 3;
    assert_eq!(game.pay_jail_fine(b), Err(Rejection::NotYourTurn));
    let amount = 50;
    assert_eq!(
        game.pay_jail_fine(a).unwrap(),
        [
            GameEvent::FinePaid { player: a, amount },
            GameEvent::FreedFromJail { player: a },
        ]
    );
    assert_eq!(game.players[0].money, 1450);
    // They then play as usual, with another turn after a double.
    let events = game.roll(a, (2, 2)).unwrap();
    assert_eq!(game.players[0].position, 14);
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: a }));
}

#[test]
fn the_jail_fine_has_to_be_affordable() {
    let (mut game, [a, _b]) = game(&[(10, Tile::Jail)]);
    game.players[0].jail_turns = 3;
    game.players[0].money = 49;
    assert_eq!(game.pay_jail_fine(a), Err(Rejection::CannotAfford));
    assert_eq!(game.players[0].jail_turns, 3);
}

#[test]
fn a_double_leaves_jail_without_an_extra_turn() {
    let (mut game, [a, b]) = game(&[(10, Tile::Jail)]);
    game.players[0].position = 10;
    game.players[0].jail_turns = 3;
    let events = game.roll(a, (2, 2)).unwrap();
    assert!(events.contains(&GameEvent::FreedFromJail { player: a }));
    assert_eq!(game.players[0].position, 14);
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
}

#[test]
fn bankruptcy_by_rent_hands_everything_to_the_owner() {
    let (mut game, [a, b, _c]) = game(&[(3, street(100, 81)), (20, street(100, 10))]);
    own(&mut game, b, &[3]);
    own(&mut game, a, &[20]);
    game.players[0].jail_cards = vec![CardDeck::Chance];
    game.players[0].money = 30;
    assert_eq!(
        game.roll(a, (1, 2)).unwrap()[2..],
        [
            GameEvent::RentPaid {
                player: a,
                owner: b,
                amount: 30
            },
            GameEvent::WentBankrupt {
                player: a,
                creditor: Some(b)
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!((game.players[0].money, game.players[1].money), (0, 1530));
    assert_eq!(game.board[20].owner(), Some(b));
    assert_eq!(game.players[1].jail_cards, [CardDeck::Chance]);
}

#[test]
fn bankruptcy_by_tax_returns_everything_to_the_bank() {
    let (mut game, [a, b, _c]) = game(&[(3, Tile::Tax { price: 200 }), (20, street(100, 10))]);
    own(&mut game, a, &[20]);
    game.board[20].deed_mut().unwrap().is_mortgaged = true;
    game.players[0].jail_cards = vec![CardDeck::Chance];
    game.players[0].money = 199;
    let events = game.roll(a, (1, 2)).unwrap();
    assert!(events.contains(&GameEvent::WentBankrupt {
        player: a,
        creditor: None
    }));
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.board[20].owner(), None);
    assert!(!game.board[20].is_mortgaged());
    assert_eq!(game.decks.chance.len(), 1, "the card is back in its deck");
}

#[test]
fn paying_with_the_last_coin_is_not_bankruptcy() {
    let (mut game, [a, _b]) = game(&[(3, Tile::Tax { price: 200 })]);
    game.players[0].money = 200;
    game.roll(a, (1, 2)).unwrap();
    assert!(!game.players[0].is_out);
    assert_eq!(game.players[0].money, 0);
}

#[test]
fn a_bankrupt_player_gets_no_extra_turn_and_is_skipped() {
    let (mut game, [a, b, c]) = game(&[(4, Tile::Tax { price: 200 })]);
    game.players[0].money = 0;
    let events = game.roll(a, (2, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    game.roll(b, (1, 2)).unwrap();
    let events = game.roll(c, (1, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
}

#[test]
fn the_last_player_standing_wins_and_the_game_stops() {
    let (mut game, [a, b]) = game(&[(3, Tile::Tax { price: 200 })]);
    game.players[0].money = 0;
    let events = game.roll(a, (1, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::GameOver { winner: b }));
    assert!(game.is_over());
    assert_eq!(game.roll(a, (1, 2)), Err(Rejection::GameOver));
    assert_eq!(game.roll(b, (1, 2)), Err(Rejection::GameOver));
    assert_eq!(game.leave(a), []);
}

#[test]
fn timing_out_rolls_or_declines_for_the_player() {
    let (mut game, [a, b]) = game(&[(3, street(100, 10))]);
    let events = game.time_out((1, 2)).unwrap();
    assert_eq!(events[0], GameEvent::TurnTimedOut { player: a });
    assert_eq!(
        events.last(),
        Some(&GameEvent::BuyOffered {
            player: a,
            position: 3
        })
    );
    let events = game.time_out((1, 2)).unwrap();
    assert_eq!(events[0], GameEvent::TurnTimedOut { player: a });
    assert_eq!(
        events.last(),
        Some(&GameEvent::AuctionStarted { position: 3 })
    );
    let events = game.time_out((1, 2)).unwrap();
    assert_eq!(
        events,
        [
            GameEvent::AuctionFailed { position: 3 },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(game.board[3].owner(), None);

    game.leave(a);
    assert_eq!(game.time_out((1, 2)), Err(Rejection::GameOver));
}

#[test]
fn leaving_on_your_turn_passes_it_to_the_next_seat() {
    let (mut game, [a, b, _c]) = game(&[]);
    assert_eq!(
        game.leave(a),
        [
            GameEvent::PlayerLeft { player: a },
            GameEvent::TurnStarted { player: b },
        ]
    );
}

#[test]
fn leaving_with_an_offer_or_a_double_pending_passes_the_turn() {
    let (mut game, [a, b, _c]) = game(&[(4, street(100, 10))]);
    game.roll(a, (2, 2)).unwrap();
    let events = game.leave(a);
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert!(game.roll(b, (1, 2)).is_ok());
}

#[test]
fn leaving_on_someone_elses_turn_does_not_move_the_turn() {
    let (mut game, [a, b, c]) = game(&[(6, street(100, 10))]);
    own(&mut game, a, &[6]);
    game.roll(a, (1, 2)).unwrap();
    assert_eq!(game.leave(a), [GameEvent::PlayerLeft { player: a }]);
    assert_eq!(game.current_player(), b);
    // Their street is for sale again instead of charging rent.
    let events = game.roll(b, (2, 4)).unwrap();
    assert_eq!(
        events.last(),
        Some(&GameEvent::BuyOffered {
            player: b,
            position: 6
        })
    );
    let events = game.buy(b).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: c }));
}

#[test]
fn when_one_player_is_left_they_win_whoever_had_the_turn() {
    for leaver in [0, 1] {
        let (mut game, ids) = game::<2>(&[]);
        let winner = ids[1 - leaver];
        assert_eq!(
            game.leave(ids[leaver]),
            [
                GameEvent::PlayerLeft {
                    player: ids[leaver]
                },
                GameEvent::GameOver { winner },
            ]
        );
    }
}
