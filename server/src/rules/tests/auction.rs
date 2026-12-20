use super::*;

/// Seat 0 has just declined the tile on 3.
fn auction<const N: usize>() -> (Game, [Uuid; N]) {
    let (mut game, ids) = game(&[(3, street(100, 10))]);
    game.roll(ids[0], (1, 2)).unwrap();
    game.decline(ids[0]).unwrap();
    (game, ids)
}

#[test]
fn the_highest_bidder_gets_the_tile() {
    let (mut game, [a, b, c]) = auction();
    game.bid(b, 10).unwrap();
    game.bid(a, 50).unwrap();
    game.bid(b, 60).unwrap();
    game.pass_auction(c).unwrap();
    let events = game.pass_auction(a).unwrap();
    assert_eq!(
        events,
        [
            GameEvent::AuctionPassed { player: a },
            GameEvent::AuctionWon {
                player: b,
                position: 3,
                amount: 60
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
    assert_eq!(game.board[3].owner(), Some(b));
    assert_eq!(game.players[1].money, 1440);
}

#[test]
fn bids_are_checked() {
    let (mut game, [a, b, c]) = auction();
    assert_eq!(game.bid(b, 9), Err(Rejection::BidTooLow));
    game.bid(b, 10).unwrap();
    assert_eq!(game.bid(b, 20), Err(Rejection::NotNow), "their own bid");
    assert_eq!(game.pass_auction(b), Err(Rejection::NotNow));
    assert_eq!(game.bid(c, 19), Err(Rejection::BidTooLow));
    assert_eq!(game.bid(c, 1501), Err(Rejection::CannotAfford));
    assert_eq!(game.bid(c, u32::MAX), Err(Rejection::CannotAfford));
    game.pass_auction(c).unwrap();
    assert_eq!(game.bid(c, 100), Err(Rejection::AlreadyPassed));
    assert_eq!(game.bid(Uuid::new_v4(), 100), Err(Rejection::NotNow));
    // Nothing else is possible meanwhile.
    assert_eq!(game.roll(a, (1, 2)), Err(Rejection::NotNow));
    assert_eq!(game.mortgage(a, 3), Err(Rejection::NotNow));
}

#[test]
fn a_tile_nobody_wants_stays_unowned() {
    let (mut game, [a, b]) = auction();
    game.pass_auction(a).unwrap();
    let events = game.pass_auction(b).unwrap();
    assert!(events.contains(&GameEvent::AuctionFailed { position: 3 }));
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.board[3].owner(), None);
}

#[test]
fn an_auction_ends_when_the_time_is_up() {
    let (mut game, [_a, b, _c]) = auction();
    game.bid(b, 10).unwrap();
    let events = game.time_out((1, 2)).unwrap();
    assert_eq!(
        events,
        [
            GameEvent::AuctionWon {
                player: b,
                position: 3,
                amount: 10
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
}

#[test]
fn an_auction_ends_when_nobody_else_can_afford_more() {
    let (mut game, [a, b, c]) = auction();
    game.players[0].money = 40;
    game.players[2].money = 0;
    game.bid(a, 30).unwrap();
    assert!(matches!(game.phase, Phase::Auction { .. }));
    let events = game.bid(b, 40).unwrap();
    assert!(events.contains(&GameEvent::AuctionWon {
        player: b,
        position: 3,
        amount: 40
    }));
    assert_eq!(game.bid(c, 50), Err(Rejection::NotNow));
}

#[test]
fn a_double_still_gives_another_turn_after_an_auction() {
    let (mut game, [a, _b]) = game(&[(4, street(100, 10))]);
    game.roll(a, (2, 2)).unwrap();
    game.decline(a).unwrap();
    let events = game.time_out((1, 2)).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: a }));
}

#[test]
fn the_auction_goes_on_without_a_player_who_leaves() {
    let (mut game, [a, b, c]) = auction();
    game.pass_auction(c).unwrap();
    game.bid(a, 500).unwrap();
    assert_eq!(game.leave(a), [GameEvent::PlayerLeft { player: a }]);
    // The bid is gone, so the others can think again.
    game.bid(c, 10).unwrap();
    let events = game.pass_auction(b).unwrap();
    assert_eq!(events.last(), Some(&GameEvent::TurnStarted { player: b }));
    assert_eq!(game.board[3].owner(), Some(c));
}

#[test]
fn leaving_can_decide_an_auction() {
    let (mut game, [a, b, c]) = auction();
    game.bid(b, 10).unwrap();
    game.pass_auction(c).unwrap();
    let events = game.leave(a);
    assert_eq!(
        events,
        [
            GameEvent::PlayerLeft { player: a },
            GameEvent::AuctionWon {
                player: b,
                position: 3,
                amount: 10
            },
            GameEvent::TurnStarted { player: b },
        ]
    );
}

#[test]
fn a_game_that_ends_during_an_auction_is_over() {
    let (mut game, [a, b]) = auction();
    game.bid(a, 10).unwrap();
    let events = game.leave(b);
    assert_eq!(events.last(), Some(&GameEvent::GameOver { winner: a }));
    assert_eq!(game.bid(a, 20), Err(Rejection::GameOver));
}
