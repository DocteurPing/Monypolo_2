//! Private games, before they start and after.

use super::server_state_tests::{
    finish_game, finished_game, rejected, sort_by_turn, Player, World,
};
use shared::protocol::{ClientMessage, Rejection, RoomSnapshot, ServerMessage};
use std::collections::HashSet;

impl World {
    /// A player who just opened a private game, with nothing left to read.
    pub(super) fn host(&self, name: &str) -> (Player, String) {
        let mut host = self.connect(name);
        self.send(&host, ClientMessage::CreateRoom);
        let code = host.room().code;
        (host, code)
    }

    fn join(&self, player: &Player, code: &str) {
        let code = code.to_owned();
        self.send(player, ClientMessage::JoinRoom { code });
    }

    /// Someone who just joined a private game.
    pub(super) fn guest(&self, name: &str, code: &str) -> Player {
        let guest = self.connect(name);
        self.join(&guest, code);
        guest
    }
}

impl Player {
    /// The latest state of the private game, out of the unread messages.
    pub(super) fn room(&mut self) -> RoomSnapshot {
        let mut rooms = self.read().into_iter().filter_map(|message| match message {
            ServerMessage::RoomStatus { room } => Some(room),
            _ => None,
        });
        rooms.next_back().expect("no private game received")
    }
}

fn names(room: &RoomSnapshot) -> Vec<&str> {
    let players = room.players.iter();
    players.map(|player| player.name.as_str()).collect()
}

#[test]
fn friends_join_with_the_code_and_the_host_starts() {
    let world = World::new();
    let (mut ann, code) = world.host("Ann");
    // However the code is typed.
    let mut bob = world.guest("Bob", &format!(" {} ", code.to_lowercase()));
    let mut cid = world.guest("Cid", &code);

    let room = ann.room();
    assert_eq!(room.code, code);
    assert_eq!(names(&room), ["Ann", "Bob", "Cid"]);
    assert_eq!(room.host().unwrap().id, ann.client.id);
    assert_eq!(bob.room(), room);
    assert_eq!(cid.room(), room);
    assert_eq!(world.state.counts(), (0, 0));

    world.send(&ann, ClientMessage::StartRoom);
    let state = cid.state();
    let names: Vec<_> = state.players.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ann", "Bob", "Cid"]);
    assert_eq!(ann.state(), state);
    assert_eq!(bob.state(), state);
    assert_eq!(world.state.counts(), (0, 1));
    assert_eq!(world.state.room_count(), 0);
}

#[test]
fn private_games_do_not_mix_with_each_other_or_the_queue() {
    let world = World::new();
    let (mut ann, first) = world.host("Ann");
    let (mut bob, second) = world.host("Bob");
    assert_ne!(first, second);
    let cid = world.connect("Cid");
    world.send(&cid, ClientMessage::JoinQueue { players: 2 });
    assert_eq!(ann.read(), []);
    assert_eq!(bob.read(), []);
    assert_eq!(world.state.counts(), (1, 0));

    let _dee = world.guest("Dee", &second);
    assert_eq!(ann.read(), []);
    assert_eq!(names(&bob.room()), ["Bob", "Dee"]);
}

#[test]
fn an_unknown_code_is_refused() {
    let world = World::new();
    let (mut ann, _) = world.host("Ann");
    let mut bob = world.connect("Bob");
    bob.read();
    // Codes have no vowels, so nobody can have the first one.
    for code in ["AEUAE", "", "B", "\u{1F3E0}", &"B".repeat(100)] {
        world.join(&bob, code);
        assert_eq!(bob.read(), rejected(Rejection::NoSuchRoom), "{code:?}");
    }
    assert_eq!(ann.read(), []);
}

#[test]
fn a_full_game_is_refused() {
    let world = World::new();
    let (mut ann, code) = world.host("Ann");
    let guests: Vec<_> = (0..5).map(|_| world.guest("Guest", &code)).collect();
    assert_eq!(ann.room().players.len(), 6);
    let mut late = world.connect("Late");
    late.read();
    world.join(&late, &code);
    assert_eq!(late.read(), rejected(Rejection::RoomFull));
    assert_eq!(ann.read(), []);

    world.send(&guests[0], ClientMessage::StopWaiting);
    world.join(&late, &code);
    assert_eq!(ann.room().players.len(), 6);
    world.send(&ann, ClientMessage::StartRoom);
    assert_eq!(late.state().players.len(), 6);
}

#[test]
fn a_game_that_has_started_is_refused_until_it_is_gone() {
    let world = World::new();
    let (ann, code) = world.host("Ann");
    let bob = world.guest("Bob", &code);
    world.send(&ann, ClientMessage::StartRoom);
    let mut late = world.connect("Late");
    late.read();
    world.join(&late, &code);
    assert_eq!(late.read(), rejected(Rejection::RoomStarted));

    world.send(&bob, ClientMessage::LeaveGame);
    assert_eq!(world.state.counts(), (0, 0));
    world.join(&late, &code);
    assert_eq!(late.read(), rejected(Rejection::NoSuchRoom));
}

#[test]
fn only_the_host_can_start_and_not_alone() {
    let world = World::new();
    let mut nobody = world.connect("Nobody");
    nobody.read();
    world.send(&nobody, ClientMessage::StartRoom);
    assert_eq!(nobody.read(), rejected(Rejection::NotInRoom));

    let (mut ann, code) = world.host("Ann");
    world.send(&ann, ClientMessage::StartRoom);
    assert_eq!(ann.read(), rejected(Rejection::NotEnoughPlayers));

    let mut bob = world.guest("Bob", &code);
    bob.read();
    world.send(&bob, ClientMessage::StartRoom);
    assert_eq!(bob.read(), rejected(Rejection::NotHost));
    assert_eq!(world.state.counts(), (0, 0));
    assert_eq!(world.state.room_count(), 1);
}

#[test]
fn the_host_adds_and_removes_computer_players() {
    let world = World::new();
    let (mut ann, code) = world.host("Ann");
    let mut bob = world.guest("Bob", &code);
    for _ in 0..3 {
        world.send(&ann, ClientMessage::AddComputer);
    }
    let room = ann.room();
    assert_eq!(bob.room(), room);
    let is_computer: Vec<_> = room.players.iter().map(|p| p.is_computer).collect();
    assert_eq!(is_computer, [false, false, true, true, true]);
    let different: HashSet<_> = names(&room).into_iter().collect();
    assert_eq!(different.len(), 5);

    let player = room.players[3].id;
    world.send(&ann, ClientMessage::RemoveComputer { player });
    let mut players = room.players;
    let removed = players.remove(3);
    assert_eq!(ann.room().players, players);
    assert_eq!(bob.room().players, players);
    // The name is free again.
    world.send(&ann, ClientMessage::AddComputer);
    let room = ann.room();
    assert_eq!(room.players[4].name, removed.name);
    assert_ne!(room.players[4].id, removed.id);

    world.send(&ann, ClientMessage::StartRoom);
    let state = bob.state();
    let shown = state.players.iter();
    let shown: Vec<_> = shown.map(|p| (p.id, &p.name, p.is_computer)).collect();
    let expected = room.players.iter();
    let expected: Vec<_> = expected.map(|p| (p.id, &p.name, p.is_computer)).collect();
    assert_eq!(shown, expected);
    assert!(state.players.iter().all(|player| player.is_connected));
}

#[test]
fn only_the_host_decides_about_computer_players() {
    let world = World::new();
    let mut nobody = world.connect("Nobody");
    let (mut ann, code) = world.host("Ann");
    let mut bob = world.guest("Bob", &code);
    world.send(&ann, ClientMessage::AddComputer);
    let computer = ann.room().players[2].id;
    let [mut cid, _other] = world.start_game();
    for player in [&mut nobody, &mut bob] {
        player.read();
    }
    for message in [
        ClientMessage::AddComputer,
        ClientMessage::RemoveComputer { player: computer },
    ] {
        for (player, reason) in [
            (&mut nobody, Rejection::NotInRoom),
            (&mut cid, Rejection::NotInRoom),
            (&mut bob, Rejection::NotHost),
        ] {
            world.send(player, message.clone());
            assert_eq!(player.read(), rejected(reason), "{message:?}");
        }
    }
    // People can't be removed, and nobody twice.
    for player in [bob.client.id, ann.client.id, cid.client.id] {
        world.send(&ann, ClientMessage::RemoveComputer { player });
        assert_eq!(ann.read(), rejected(Rejection::NoSuchComputer));
    }
    let player = computer;
    world.send(&ann, ClientMessage::RemoveComputer { player });
    assert_eq!(names(&ann.room()), ["Ann", "Bob"]);
    world.send(&ann, ClientMessage::RemoveComputer { player });
    assert_eq!(ann.read(), rejected(Rejection::NoSuchComputer));
}

#[test]
fn computer_players_take_up_seats() {
    let world = World::new();
    let (mut ann, code) = world.host("Ann");
    for _ in 0..5 {
        world.send(&ann, ClientMessage::AddComputer);
    }
    let room = ann.room();
    assert_eq!(room.players.len(), 6);
    world.send(&ann, ClientMessage::AddComputer);
    assert_eq!(ann.read(), rejected(Rejection::RoomFull));
    let mut late = world.connect("Late");
    late.read();
    world.join(&late, &code);
    assert_eq!(late.read(), rejected(Rejection::RoomFull));

    let player = room.players[1].id;
    world.send(&ann, ClientMessage::RemoveComputer { player });
    world.join(&late, &code);
    assert_eq!(late.room().players.len(), 6);
}

type Leave = fn(&World, &Player);

/// Both ways to stop waiting.
const WAYS_TO_LEAVE: [Leave; 2] = [
    |world, player| world.send(player, ClientMessage::StopWaiting),
    |world, player| world.disconnect(player),
];

#[test]
fn whoever_leaves_is_taken_off_the_list() {
    for leave in WAYS_TO_LEAVE {
        let world = World::new();
        let (mut ann, code) = world.host("Ann");
        let mut bob = world.guest("Bob", &code);
        let _cid = world.guest("Cid", &code);
        ann.read();
        bob.read();
        leave(&world, &bob);
        assert_eq!(names(&ann.room()), ["Ann", "Cid"]);
        let messages = bob.read();
        assert!(messages.iter().all(|m| *m == ServerMessage::WaitingStopped));
    }
}

#[test]
fn the_next_player_becomes_the_host_when_the_host_leaves() {
    for leave in WAYS_TO_LEAVE {
        let world = World::new();
        let (ann, code) = world.host("Ann");
        let mut bob = world.guest("Bob", &code);
        let mut cid = world.guest("Cid", &code);
        leave(&world, &ann);
        let room = bob.room();
        assert_eq!(names(&room), ["Bob", "Cid"]);
        assert_eq!(room.host().unwrap().id, bob.client.id);
        assert_eq!(room.code, code, "others can still join");

        // Whoever comes back is the last one.
        let ann = world.guest("Ann", &code);
        assert_eq!(names(&cid.room()), ["Bob", "Cid", "Ann"]);
        world.send(&ann, ClientMessage::StartRoom);
        assert_eq!(world.state.counts(), (0, 0));
        world.send(&bob, ClientMessage::StartRoom);
        assert_eq!(cid.state().players.len(), 3);
    }
}

#[test]
fn a_computer_player_never_becomes_the_host() {
    for leave in WAYS_TO_LEAVE {
        let world = World::new();
        let (ann, code) = world.host("Ann");
        world.send(&ann, ClientMessage::AddComputer);
        let mut bob = world.guest("Bob", &code);
        leave(&world, &ann);
        let room = bob.room();
        assert_eq!(room.players.len(), 2);
        assert!(room.players[0].is_computer);
        assert_eq!(room.host().unwrap().id, bob.client.id);
        // The new host has the same rights.
        world.send(&bob, ClientMessage::AddComputer);
        assert_eq!(bob.room().players.len(), 3);

        // Nobody is left to start it.
        leave(&world, &bob);
        assert_eq!(world.state.room_count(), 0);
    }
}

#[test]
fn an_empty_private_game_disappears() {
    for leave in WAYS_TO_LEAVE {
        let world = World::new();
        let (ann, code) = world.host("Ann");
        let bob = world.guest("Bob", &code);
        leave(&world, &ann);
        assert_eq!(world.state.room_count(), 1);
        leave(&world, &bob);
        assert_eq!(world.state.room_count(), 0);

        let mut cid = world.connect("Cid");
        cid.read();
        world.join(&cid, &code);
        assert_eq!(cid.read(), rejected(Rejection::NoSuchRoom));
    }
}

#[test]
fn nobody_waits_in_two_places_at_once() {
    let world = World::new();
    let (mut ann, _) = world.host("Ann");
    let (mut bob, code) = world.host("Bob");
    let ways_to_wait = || {
        [
            ClientMessage::JoinQueue { players: 2 },
            ClientMessage::CreateRoom,
            ClientMessage::JoinRoom { code: code.clone() },
        ]
    };
    for message in ways_to_wait() {
        world.send(&ann, message);
        assert_eq!(ann.read(), rejected(Rejection::AlreadyInRoom));
    }

    let mut cid = world.connect("Cid");
    world.send(&cid, ClientMessage::JoinQueue { players: 3 });
    cid.read();
    for message in ways_to_wait() {
        world.send(&cid, message);
        assert_eq!(cid.read(), rejected(Rejection::AlreadyInQueue));
    }

    let [mut dee, _other] = world.start_game();
    for message in ways_to_wait() {
        world.send(&dee, message);
        assert_eq!(dee.read(), rejected(Rejection::AlreadyInGame));
    }
    assert_eq!(bob.read(), []);
    assert_eq!(world.state.counts(), (1, 1));
    assert_eq!(world.state.room_count(), 2);

    // Once they stop waiting, they can wait elsewhere.
    for player in [&ann, &cid] {
        world.send(player, ClientMessage::StopWaiting);
        world.join(player, &code);
    }
    assert_eq!(names(&bob.room()), ["Bob", "Ann", "Cid"]);
    assert_eq!(world.state.counts(), (0, 1));
    assert_eq!(world.state.room_count(), 1);
}

/// Happens when the host starts just before the message arrives.
#[test]
fn leaving_too_late_does_not_hide_the_game() {
    let world = World::new();
    let (ann, code) = world.host("Ann");
    let mut bob = world.guest("Bob", &code);
    world.send(&ann, ClientMessage::StartRoom);
    bob.read();
    world.send(&bob, ClientMessage::StopWaiting);
    assert_eq!(bob.read(), rejected(Rejection::AlreadyInGame));
}

/// Happens when someone changes to another network: the server only notices
/// much later that the first connection is gone.
#[test]
fn someone_with_a_new_connection_does_not_wait_twice() {
    let world = World::new();
    let (mut ann, code) = world.host("Ann");
    let bob = world.guest("Bob", &code);
    let back = world.connect_with("Bob", Some(bob.client.token));
    assert_eq!(names(&ann.room()), ["Ann"]);
    world.join(&back, &code);
    assert_eq!(names(&ann.room()), ["Ann", "Bob"]);
    // The end of the old connection must not affect the new one.
    world.disconnect(&bob);
    assert_eq!(ann.read(), []);

    let dee = world.connect("Dee");
    world.send(&dee, ClientMessage::JoinQueue { players: 3 });
    world.connect_with("Dee", Some(dee.client.token));
    assert_eq!(world.state.counts(), (0, 0));
}

#[test]
fn a_rematch_keeps_the_group_and_its_code() {
    let world = World::new();
    let (ann, code) = world.host("Ann");
    let bob = world.guest("Bob", &code);
    world.send(&ann, ClientMessage::StartRoom);
    let mut players = [ann, bob];
    sort_by_turn(&mut players);
    finish_game(&world, &mut players);
    let mut late = world.connect("Late");
    late.read();

    for player in &players {
        // The game is over, but the others may want to play on.
        world.join(&late, &code);
        assert_eq!(late.read(), rejected(Rejection::RoomStarted));
        world.send(player, ClientMessage::Rematch);
    }
    let state = players[0].state();
    let names: HashSet<_> = state.players.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, HashSet::from(["Ann", "Bob"]));
    assert_eq!(world.state.counts(), (0, 1));
    world.join(&late, &code);
    assert_eq!(late.read(), rejected(Rejection::RoomStarted));
}

#[test]
fn a_finished_game_can_be_left_for_a_private_one() {
    let world = World::new();
    let [mut ann, bob] = finished_game(&world);
    ann.read();
    // A code that doesn't work is no reason to lose the rematch.
    world.join(&bob, "AEUAE");
    assert_eq!(ann.read(), []);
    world.send(&bob, ClientMessage::CreateRoom);
    let status = ServerMessage::RematchStatus {
        ready: 0,
        players: 1,
    };
    assert_eq!(ann.read(), [status]);
    assert_eq!(world.state.counts(), (0, 0));
    assert_eq!(world.state.room_count(), 1);
}
