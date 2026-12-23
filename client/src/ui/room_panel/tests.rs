use crate::communication::NetworkEvent;
use crate::screens::GameStateEnum;
use crate::test_client::Client;
use shared::protocol::{ClientMessage, Rejection, RoomPlayer, RoomSnapshot, ServerMessage};
use uuid::Uuid;

/// Those with the names of robots are computer players.
fn receive_room(client: &mut Client, players: &[(Uuid, &str)]) {
    let players = players.iter().map(|(id, name)| RoomPlayer {
        id: *id,
        name: (*name).to_owned(),
        is_computer: ["Bolt", "Chip"].contains(name),
    });
    let room = RoomSnapshot {
        code: "K7QMX".to_owned(),
        players: players.collect(),
    };
    client.receive(ServerMessage::RoomStatus { room });
}

#[test]
fn the_host_sees_the_code_and_starts_once_someone_is_there() {
    let mut client = Client::new();
    let (me, other) = (client.me, client.other);
    receive_room(&mut client, &[(me, "Me")]);
    assert_eq!(client.screen(), GameStateEnum::Game);
    for text in ["K7QMX", "Players (1 of 6)", "Me", "host, you"] {
        assert!(client.shows(text), "{text}");
    }
    assert!(client.shows("Waiting for someone to join"));
    assert!(!client.shows("Waiting for other players..."));
    assert!(!client.has_button("Start game"));

    receive_room(&mut client, &[(me, "Me"), (other, "Other")]);
    assert!(client.shows("Other"));
    client.click("Start game");
    assert_eq!(client.sent(), [ClientMessage::StartRoom]);
    assert!(!client.has_button("Start game"), "it is only sent once");

    // For example because the other one has just left.
    let reason = Rejection::NotEnoughPlayers;
    client.receive(ServerMessage::Rejected { reason });
    assert!(client.shows("It takes at least 2 players"));
    assert!(client.has_button("Start game"));

    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    assert!(!client.shows("K7QMX"));
    assert!(client.has_button("Roll (Space)"));
}

#[test]
fn guests_wait_for_the_host_and_can_take_over() {
    let mut client = Client::new();
    let (me, other) = (client.me, client.other);
    receive_room(&mut client, &[(other, "Other"), (me, "Me")]);
    assert!(client.shows("Waiting for Other to start"));
    assert!(client.shows("host") && client.shows("you"));
    assert!(!client.has_button("Start game"));
    receive_room(&mut client, &[(me, "Me"), (Uuid::new_v4(), "Cid")]);
    assert!(!client.shows("Other"));
    assert!(client.has_button("Start game"));
}

#[test]
fn the_host_chooses_the_computer_players() {
    let mut client = Client::new();
    let me = client.me;
    let [bolt, chip] = [Uuid::new_v4(), Uuid::new_v4()];
    receive_room(&mut client, &[(me, "Me")]);
    assert!(!client.shows("computer"));
    client.click("Add a computer");
    assert_eq!(client.sent(), [ClientMessage::AddComputer]);

    receive_room(&mut client, &[(me, "Me"), (bolt, "Bolt"), (chip, "Chip")]);
    let texts = client.texts();
    let count = |text: &str| texts.iter().filter(|shown| *shown == text).count();
    assert_eq!((count("computer"), count("Remove")), (2, 2));
    assert!(!client.has_button("Remove 0"), "that is a person");
    client.click("Remove 2");
    let player = chip;
    assert_eq!(client.sent(), [ClientMessage::RemoveComputer { player }]);
    // It is possible to go on right away.
    client.click("Start game");
    assert_eq!(client.sent(), [ClientMessage::StartRoom]);
    assert!(!client.has_button("Add a computer") && !client.has_button("Remove 1"));
}

#[test]
fn a_full_game_has_no_room_for_the_computer() {
    let mut client = Client::new();
    let (me, other) = (client.me, client.other);
    let mut players = vec![(me, "Me"), (other, "Other"), (Uuid::new_v4(), "Bolt")];
    players.resize_with(6, || (Uuid::new_v4(), "Friend"));
    receive_room(&mut client, &players);
    assert!(!client.has_button("Add a computer"));
    assert!(client.has_button("Remove 2"));
    // For example because a friend was faster.
    let reason = Rejection::RoomFull;
    client.receive(ServerMessage::Rejected { reason });
    assert!(client.shows("This game is full (6 players)"));
    receive_room(&mut client, &players[..5]);
    assert!(client.has_button("Add a computer"));
}

#[test]
fn guests_see_who_is_a_computer_but_cannot_change_it() {
    let mut client = Client::new();
    let (me, other) = (client.me, client.other);
    let bolt = Uuid::new_v4();
    // The first one is not always the host.
    receive_room(&mut client, &[(bolt, "Bolt"), (other, "Other"), (me, "Me")]);
    assert!(client.shows("Waiting for Other to start"));
    for text in ["computer", "host", "you"] {
        assert!(client.shows(text), "{text}");
    }
    assert!(!client.has_button("Add a computer") && !client.has_button("Remove 0"));
    receive_room(&mut client, &[(bolt, "Bolt"), (me, "Me")]);
    assert!(client.shows("host, you"));
    assert!(client.has_button("Add a computer") && client.has_button("Remove 0"));
}

#[test]
fn a_private_game_can_be_left() {
    let mut client = Client::new();
    let me = client.me;
    receive_room(&mut client, &[(me, "Me")]);
    assert!(client.shows("Leave"));
    client.click("Cancel");
    assert_eq!(client.sent(), [ClientMessage::StopWaiting]);
    client.receive(ServerMessage::WaitingStopped);
    assert_eq!(client.screen(), GameStateEnum::Menu);
    assert!(client.state().room.is_none());
}

#[test]
fn it_is_easy_to_get_back_after_losing_the_connection() {
    let mut client = Client::new();
    let (me, other) = (client.me, client.other);
    receive_room(&mut client, &[(me, "Me"), (other, "Other")]);
    client.network(NetworkEvent::Disconnected);
    assert!(client.shows("The connection was lost. Trying to get back..."));
    assert!(!client.has_button("Start game"));
    client.network(NetworkEvent::Connected);
    client.welcome(Uuid::new_v4());
    assert_eq!(client.screen(), GameStateEnum::Menu);
    client.click("Join");
    let code = "K7QMX".to_owned();
    assert_eq!(client.sent(), [ClientMessage::JoinRoom { code }]);
}
