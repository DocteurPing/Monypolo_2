use crate::test_client::Client;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use shared::protocol::{ClientMessage, GameEvent, Phase, ServerMessage};
use uuid::Uuid;

fn press(client: &mut Client, key: KeyCode) {
    client.press(key, Key::Character("x".into()));
}

fn auction(bid: u32, bidder: Option<Uuid>, passed: Vec<Uuid>) -> Phase {
    Phase::Auction {
        position: 39,
        bid,
        bidder,
        passed,
    }
}

#[test]
fn leaving_jail_is_offered_when_it_is_possible() {
    let mut client = Client::in_game();
    assert!(!client.has_button("Pay"));
    client.update(|game| game.players[0].jail_turns = 3);
    assert!(client.shows("You are in jail. Roll a double to get out."));
    assert!(client.shows("Pay $50 (P)"));
    assert!(!client.has_button("Use card (C)"));
    press(&mut client, KeyCode::KeyC);
    press(&mut client, KeyCode::KeyP);
    assert_eq!(client.sent(), [ClientMessage::PayJailFine]);

    client.update(|game| {
        game.players[0].money = 49;
        game.players[0].jail_cards = 1;
        game.players[0].jail_turns = 1;
    });
    assert!(client.shows("Your last try in jail: without a double you pay $50"));
    assert!(!client.has_button("Pay"));
    client.click("Use card (C)");
    assert_eq!(client.sent(), [ClientMessage::UseJailCard]);
}

#[test]
fn a_tile_that_is_too_expensive_can_only_be_auctioned_for_now() {
    let mut client = Client::in_game();
    client.update(|game| {
        game.players[0].position = 39;
        game.players[0].money = 100;
        game.phase = Phase::AwaitingBuyDecision;
    });
    assert!(!client.has_button("Buy (B)"));
    assert!(client.shows("It costs $400, but you have $100. Click your tiles to raise money."));
    press(&mut client, KeyCode::KeyB);
    client.click("Auction (N)");
    assert_eq!(client.sent(), [ClientMessage::Decline]);
}

#[test]
fn everyone_can_bid_in_an_auction() {
    let mut client = Client::in_game();
    let other = client.other;
    client.update(|game| {
        game.current_player = other;
        game.phase = auction(0, None, vec![]);
    });
    for text in [
        "Auction: Boardwalk",
        "No bids yet",
        "Bid $10 (B)",
        "Bid $100",
    ] {
        assert!(client.shows(text), "{text}");
    }
    client.click("Bid +50");
    assert_eq!(client.sent(), [ClientMessage::Bid { amount: 50 }]);

    client.update(|game| game.phase = auction(1200, Some(other), vec![]));
    assert!(client.shows("$1200"));
    assert!(client.shows("Other has the highest bid. You have $1234."));
    assert!(!client.has_button("Bid +50"), "too expensive");
    press(&mut client, KeyCode::KeyB);
    assert_eq!(client.sent(), [ClientMessage::Bid { amount: 1210 }]);

    client.update(|_| {});
    press(&mut client, KeyCode::KeyN);
    assert_eq!(client.sent(), [ClientMessage::PassAuction]);
}

#[test]
fn nobody_bids_against_themselves_or_after_passing() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    client.update(|game| game.phase = auction(50, Some(me), vec![other]));
    assert!(client.shows("You have the highest bid"));
    assert!(client.shows("passed") && client.shows("leads"));
    for button in ["Bid +10", "Pass (N)", "Roll (Space)", "Trade (T)"] {
        assert!(!client.has_button(button), "{button}");
    }
    client.update(|game| game.phase = auction(50, Some(other), vec![me]));
    assert!(client.shows("Other has the highest bid. You passed."));
    assert!(!client.has_button("Bid +10") && !client.has_button("Pass (N)"));
}

#[test]
fn a_debt_says_who_gets_how_much() {
    let mut client = Client::in_game();
    let creditor = Some(client.other);
    let amount = 1300;
    client.update(|game| game.phase = Phase::AwaitingPayment { amount, creditor });
    assert!(client.shows("You owe Other $1300"));
    assert!(client.shows("You have $1234. Click your tiles to mortgage them or sell houses."));
    assert!(!client.has_button("Roll (Space)"));
    let creditor = None;
    client.update(|game| game.phase = Phase::AwaitingPayment { amount, creditor });
    assert!(client.shows("You have to pay $1300"));
    let other = client.other;
    client.update(|game| game.current_player = other);
    assert!(client.shows("Has to raise $1300"));
}

#[test]
fn nothing_but_selling_is_possible_with_a_debt() {
    let mut client = Client::in_game();
    let me = client.me;
    client.update(|game| {
        game.board[1].set_owner(Some(me));
        game.board[3].set_owner(Some(me));
        game.board[5].set_owner(Some(me));
        game.board[5].deed_mut().unwrap().is_mortgaged = true;
        let (amount, creditor) = (1300, None);
        game.phase = Phase::AwaitingPayment { amount, creditor };
    });
    client.click_tile(1);
    assert!(client.has_button("Mortgage"));
    assert!(!client.has_button("Build"));
    client.click_tile(5);
    assert!(!client.has_button("Pay back"));
}

#[test]
fn what_happened_is_logged() {
    let mut client = Client::in_game();
    let (player, position) = (client.other, 1);
    let amount = 80;
    let state = client.snapshot();
    let events = vec![
        GameEvent::AuctionWon {
            player,
            position,
            amount,
        },
        GameEvent::HouseBuilt {
            player,
            position,
            houses: 5,
            cost: 50,
        },
    ];
    client.receive(ServerMessage::GameUpdated { events, state });
    assert!(client.shows("Other won Mediterranean Avenue for $80!"));
    assert!(client.shows("Other built a hotel on Mediterranean Avenue"));
}
