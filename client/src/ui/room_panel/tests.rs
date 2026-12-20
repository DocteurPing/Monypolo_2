use crate::communication::NetworkEvent;
use crate::screens::GameStateEnum;
use crate::test_client::Client;
use shared::protocol::{ClientMessage, Rejection, RoomPlayer, RoomSnapshot, ServerMessage};
use uuid::Uuid;

fn receive_room(client: &mut Client, players: &[(Uuid, &str)]) {
    let players = players.iter().map(|(id, name)| RoomPlayer {
        id: *id,
        name: (*name).to_owned(),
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
