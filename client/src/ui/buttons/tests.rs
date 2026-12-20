use crate::test_client::Client;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use shared::protocol::{ClientMessage, Phase, Rejection, ServerMessage};

fn press_turn_keys(client: &mut Client) {
    client.press(KeyCode::Space, Key::Space);
    client.press(KeyCode::KeyB, Key::Character("b".into()));
    client.press(KeyCode::KeyN, Key::Character("n".into()));
}

#[test]
fn keys_only_do_what_is_possible() {
    let mut client = Client::in_game();
    press_turn_keys(&mut client);
    assert_eq!(client.sent(), [ClientMessage::Roll]);

    client.update(|game| {
        game.players[0].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    press_turn_keys(&mut client);
    assert_eq!(client.sent(), [ClientMessage::Buy]);

    let other = client.other;
    client.update(|game| game.current_player = other);
    press_turn_keys(&mut client);
    assert_eq!(client.sent(), []);
}

#[test]
fn an_answer_is_only_sent_once() {
    let mut client = Client::in_game();
    client.update(|game| {
        game.players[0].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    client.click("Buy (B)");
    assert!(!client.shows("Buy (B)"));
    assert!(!client.shows("Auction (N)"));
    press_turn_keys(&mut client);
    assert_eq!(client.sent(), [ClientMessage::Buy]);

    // The player has to answer again if the server didn't accept it.
    let reason = Rejection::CannotAfford;
    client.receive(ServerMessage::Rejected { reason });
    client.click("Auction (N)");
    assert_eq!(client.sent(), [ClientMessage::Decline]);
}

#[test]
fn leaving_has_to_be_confirmed() {
    let mut client = Client::in_game();
    client.click("Leave");
    assert_eq!(client.sent(), []);
    assert!(client.shows("Really leave?"));
    client.click("Leave");
    assert_eq!(client.sent(), [ClientMessage::LeaveGame]);
}

#[test]
fn the_question_whether_to_leave_goes_away() {
    let mut client = Client::in_game();
    client.click("Leave");
    client.wait(3.1);
    assert!(!client.shows("Really leave?"));
    client.click("Leave");
    assert_eq!(client.sent(), []);
}

#[test]
fn waiting_for_players_can_be_cancelled() {
    let mut client = Client::new();
    client.click("Join game");
    client.sent();
    client.receive(ServerMessage::QueueStatus {
        waiting: 1,
        players: 2,
    });
    assert!(client.shows("Waiting for other players... (1 of 2)"));
    assert!(!client.shows("Leave"));
    client.click("Cancel");
    assert_eq!(client.sent(), [ClientMessage::StopWaiting]);
}
