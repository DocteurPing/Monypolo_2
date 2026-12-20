use crate::communication::NetworkEvent;
use crate::screens::GameStateEnum;
use crate::test_client::Client;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use shared::protocol::{ClientMessage, Rejection, ServerMessage, PROTOCOL_VERSION};

fn type_name(client: &mut Client, name: &str) {
    for c in name.chars() {
        client.press(KeyCode::KeyA, Key::Character(c.to_string().into()));
    }
}

fn hello(name: &str) -> ClientMessage {
    ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name: name.to_owned(),
        token: None,
    }
}

#[test]
fn a_name_is_confirmed_with_enter_or_the_button() {
    let mut client = Client::nameless();
    assert!(!client.shows("Join game"));
    type_name(&mut client, "Ann");
    client.press(KeyCode::Enter, Key::Enter);
    assert_eq!(client.sent(), [hello("Ann")]);
    // It can be changed until the server has accepted it.
    type_name(&mut client, "a");
    client.click("Set name");
    assert_eq!(client.sent(), [hello("Anna")]);

    client.welcome(client.me);
    assert!(client.shows("Playing as Anna"));
    assert!(!client.shows("Set name"));
    client.press(KeyCode::Enter, Key::Enter);
    assert_eq!(client.sent(), []);
}

#[test]
fn names_can_have_accents() {
    let mut client = Client::nameless();
    // As long as allowed, when counted in letters and not in bytes.
    let name = "Éléonore Müller-Brûl";
    type_name(&mut client, name);
    type_name(&mut client, "é");
    client.press(KeyCode::Enter, Key::Enter);
    assert_eq!(client.sent(), [hello(name)]);
    client.welcome(client.me);
    assert!(client.shows(&format!("Playing as {name}")));
}

#[test]
fn a_name_is_needed() {
    let mut client = Client::nameless();
    client.click("Set name");
    assert_eq!(client.sent(), []);
    assert!(client.shows("Please enter a name of 1 to 20 characters"));
}

#[test]
fn the_player_chooses_how_many_play() {
    let mut client = Client::new();
    client.click("4");
    client.click("Join game");
    assert_eq!(client.sent(), [ClientMessage::JoinQueue { players: 4 }]);
    assert_eq!(client.screen(), GameStateEnum::Game);
    assert!(client.shows("Waiting for other players..."));
}

#[test]
fn joining_needs_a_connection() {
    let mut client = Client::new();
    client.network(NetworkEvent::Disconnected);
    assert!(client.texts().iter().any(|t| t.starts_with("Connecting")));
    client.click("Join game");
    assert_eq!(client.sent(), []);
    assert_eq!(client.screen(), GameStateEnum::Menu);
    assert!(client.shows("There is no connection to the server"));
}

#[test]
fn a_code_is_confirmed_with_enter_or_the_button() {
    let mut client = Client::new();
    let join = ClientMessage::JoinRoom {
        code: "K7QMX".to_owned(),
    };
    type_name(&mut client, "k7qmx");
    client.press(KeyCode::Enter, Key::Enter);
    assert_eq!(client.sent(), std::slice::from_ref(&join));
    client.click("Join");
    client.click("Create private game");
    client.click("Join game");
    assert_eq!(client.sent(), [], "the server has to answer first");

    // What was wrong is shown in the menu, where the code can be corrected.
    for (reason, text) in [
        (Rejection::NoSuchRoom, "There is no game with this code"),
        (Rejection::RoomFull, "This game is full (6 players)"),
        (Rejection::RoomStarted, "This game has already started"),
    ] {
        client.receive(ServerMessage::Rejected { reason });
        assert_eq!(client.screen(), GameStateEnum::Menu);
        assert!(client.shows(text), "{text}");
        client.click("Join");
        assert!(!client.shows(text), "{text}");
        assert_eq!(client.sent(), std::slice::from_ref(&join));
    }
}

#[test]
fn a_code_has_to_be_complete() {
    let mut client = Client::new();
    client.press(KeyCode::Enter, Key::Enter);
    assert!(client.shows("Or enter a friend's code"));
    type_name(&mut client, "k7q");
    client.click("Join");
    assert!(client.shows("A code has 5 characters"));
    assert_eq!(client.sent(), []);
}

#[test]
fn a_private_game_can_be_created() {
    let mut client = Client::new();
    client.click("Create private game");
    assert_eq!(client.sent(), [ClientMessage::CreateRoom]);
    assert_eq!(client.screen(), GameStateEnum::Menu);
}
