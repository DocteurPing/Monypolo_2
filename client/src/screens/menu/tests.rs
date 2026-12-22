use super::*;
use crate::communication::NetworkEvent;
use crate::test_client::Client;
use bevy::input::keyboard::Key;
use shared::protocol::{Rejection, ServerMessage};

fn type_name(client: &mut Client, name: &str) {
    for c in name.chars() {
        client.press(KeyCode::KeyA, Key::Character(c.to_string().into()));
    }
}

/// Empties the field for the address, and types this one.
fn type_address(client: &mut Client, address: &str) {
    if client.app.world().resource::<LoginFocus>().0 != MenuInput::Address {
        client.press(KeyCode::Tab, Key::Tab);
    }
    let length = typed_address(client).chars().count();
    for _ in 0..length {
        client.press(KeyCode::Backspace, Key::Backspace);
    }
    type_name(client, address);
}

fn typed_address(client: &mut Client) -> String {
    let world = client.app.world_mut();
    let mut inputs = world.query::<(&MenuInput, &TextInputValue)>();
    let mut inputs = inputs.iter(world);
    let input = inputs.find(|(input, _)| **input == MenuInput::Address);
    input.unwrap().1 .0.clone()
}

fn login(address: &str, name: &str) -> Login {
    let (address, name) = (address.to_owned(), name.to_owned());
    Login { address, name }
}

#[test]
fn a_name_is_confirmed_with_enter_or_the_button() {
    let mut client = Client::nameless();
    assert!(!client.shows("Join game"));
    type_name(&mut client, "Ann");
    client.press(KeyCode::Enter, Key::Enter);
    assert_eq!(client.logins(), [login(DEFAULT_ADDRESS, "Ann")]);
    // It can be changed until the server has accepted it.
    type_name(&mut client, "a");
    client.click("Connect");
    assert_eq!(client.logins(), [login(DEFAULT_ADDRESS, "Anna")]);

    client.welcome(client.me);
    assert!(client.shows("Playing as Anna"));
    assert!(client.shows("on 127.0.0.1:8080"));
    assert!(!client.shows("Connect"));
    client.press(KeyCode::Enter, Key::Enter);
    assert_eq!(client.logins(), []);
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
    assert_eq!(client.logins(), [login(DEFAULT_ADDRESS, name)]);
    client.welcome(client.me);
    assert!(client.shows(&format!("Playing as {name}")));
}

#[test]
fn a_name_is_needed() {
    let mut client = Client::nameless();
    client.click("Connect");
    assert_eq!(client.logins(), []);
    assert!(client.shows("Please enter a name of 1 to 20 characters"));
}

#[test]
fn the_player_chooses_the_server() {
    let mut client = Client::nameless();
    type_name(&mut client, "Ann");
    for (typed, address) in [
        ("192.168.1.20", "192.168.1.20:8080"),
        ("192.168.1.20:9000", "192.168.1.20:9000"),
        ("my-pc.local", "my-pc.local:8080"),
        ("", DEFAULT_ADDRESS),
    ] {
        type_address(&mut client, typed);
        client.press(KeyCode::Enter, Key::Enter);
        assert_eq!(client.logins(), [login(address, "Ann")], "{typed:?}");
        assert!(client.shows(&format!("Connecting to {address}...")));
    }
}

#[test]
fn an_address_has_to_make_sense() {
    let mut client = Client::nameless();
    type_name(&mut client, "Ann");
    type_address(&mut client, "192.168.1.20:");
    client.click("Connect");
    let problem = "An address looks like 192.168.1.20";
    assert!(client.shows(problem));
    assert_eq!(client.logins(), []);
    type_name(&mut client, "81");
    client.click("Connect");
    assert!(!client.shows(problem));
    assert_eq!(client.logins(), [login("192.168.1.20:81", "Ann")]);
}

#[test]
fn a_wrong_address_can_be_corrected() {
    let mut client = Client::nameless();
    type_name(&mut client, "Ann");
    type_address(&mut client, "192.168.1.2");
    client.click("Connect");
    let problem = "No server answers at this address";
    assert!(!client.shows(problem), "it can still answer");
    client.network(NetworkEvent::Disconnected);
    assert!(client.shows(problem));
    assert!(client.shows("Connecting to 192.168.1.2:8080..."));

    type_name(&mut client, "0");
    client.click("Connect");
    assert!(!client.shows(problem), "this is about the last one");
    assert_eq!(
        client.logins(),
        ["192.168.1.2:8080", "192.168.1.20:8080"].map(|address| login(address, "Ann"))
    );
    client.network(NetworkEvent::Connected);
    client.welcome(client.me);
    assert!(client.shows("on 192.168.1.20:8080"));
    assert!(client.has_button("Join game"));
    assert!(client.texts().iter().all(|t| !t.starts_with("Connecting")));
}

#[test]
fn a_server_can_refuse_a_player() {
    let mut client = Client::nameless();
    type_name(&mut client, "Ann");
    client.click("Connect");
    let refusal = NetworkEvent::Refused(Rejection::IncompatibleVersion);
    let text = "This version of the game doesn't match the server's";
    client.network(refusal);
    assert!(client.shows(text));
    client.click("Connect");
    assert!(!client.shows(text));

    // The server may also have been replaced in the middle of a game.
    client.welcome(client.me);
    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    client.network(NetworkEvent::Disconnected);
    client.network(NetworkEvent::Refused(Rejection::IncompatibleVersion));
    assert_eq!(client.screen(), GameStateEnum::Menu);
    assert!(client.shows(text));
    assert!(client.has_button("Connect"));
}

#[test]
fn name_and_server_can_be_changed_later() {
    let mut client = Client::nameless();
    type_name(&mut client, "Ann");
    type_address(&mut client, "192.168.1.20");
    client.click("Connect");
    client.welcome(client.me);
    client.logins();

    // Until something is different, nothing happens to the connection.
    client.click("Change");
    assert!(!client.has_button("Join game"));
    client.click("Connect");
    assert!(client.has_button("Join game"));
    assert_eq!(client.logins(), []);

    client.click("Change");
    type_address(&mut client, "192.168.1.30");
    client.click("Connect");
    assert_eq!(client.logins(), [login("192.168.1.30:8080", "Ann")]);
    assert!(!client.has_button("Join game"), "it has to answer first");
    client.welcome(Uuid::new_v4());
    assert!(client.shows("on 192.168.1.30:8080"));

    client.click("Change");
    client.press(KeyCode::Tab, Key::Tab);
    type_name(&mut client, "a");
    client.click("Connect");
    assert_eq!(client.logins(), [login("192.168.1.30:8080", "Anna")]);
}

#[test]
fn a_server_that_comes_back_does_not_interrupt_a_change() {
    let mut client = Client::new();
    client.click("Change");
    client.network(NetworkEvent::Disconnected);
    client.network(NetworkEvent::Connected);
    client.welcome(Uuid::new_v4());
    assert!(client.has_button("Connect"));
}

#[test]
fn the_server_cannot_be_changed_during_a_game() {
    let mut client = Client::nameless();
    type_name(&mut client, "Me");
    client.click("Connect");
    assert_eq!(client.logins().len(), 1);
    let state = client.snapshot();
    // They press the button in the moment in which they get back into a game.
    let world = client.app.world_mut();
    let mut buttons = world.query::<(Entity, &Name)>();
    let mut buttons = buttons.iter(world);
    let connect = buttons.find(|(_, name)| name.as_str() == "Connect");
    let connect = connect.unwrap().0;
    world.entity_mut(connect).insert(Interaction::Pressed);
    client.receive(ServerMessage::GameJoined { state });
    assert_eq!(client.logins(), []);
    assert_eq!(client.screen(), GameStateEnum::Game);
    for button in ["Connect", "Change"] {
        assert!(!client.has_button(button), "{button}");
    }
}

#[test]
fn the_last_login_is_offered_again_after_a_game() {
    let mut client = Client::nameless();
    type_name(&mut client, "Me");
    type_address(&mut client, "192.168.1.20");
    client.click("Connect");
    client.welcome(client.me);
    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    client.receive(ServerMessage::GameLeft);
    assert!(client.shows("Playing as Me"));
    assert!(client.shows("on 192.168.1.20:8080"));
    client.logins();
    client.click("Change");
    assert_eq!(typed_address(&mut client), "192.168.1.20:8080");
    type_address(&mut client, "192.168.1.30");
    client.click("Connect");
    assert_eq!(client.logins(), [login("192.168.1.30:8080", "Me")]);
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
