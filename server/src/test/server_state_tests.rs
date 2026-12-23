use crate::client::{Client, Outbox};
use crate::server_state::ServerState;
use crate::session::TimeLimits;
use shared::protocol::{
    decode, ClientMessage, GameEvent, GameSnapshot, Phase, Rejection, ServerMessage, TradeItems,
};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Receiver;
use uuid::Uuid;

/// A server and a clock that only moves when told to.
pub(super) struct World {
    pub(super) state: ServerState,
    now: Instant,
}

pub(super) struct Player {
    pub(super) client: Client,
    lines: Receiver<String>,
}

impl World {
    pub(super) fn new() -> Self {
        World {
            state: ServerState::default(),
            now: Instant::now(),
        }
    }

    pub(super) fn connect(&self, name: &str) -> Player {
        self.connect_with(name, None)
    }

    pub(super) fn connect_with(&self, name: &str, token: Option<Uuid>) -> Player {
        let (outbox, lines) = Outbox::new();
        let client = self.state.hello(name, token, outbox, self.now);
        Player { client, lines }
    }

    pub(super) fn send(&self, player: &Player, message: ClientMessage) {
        self.state.handle(&player.client, message, self.now);
    }

    pub(super) fn disconnect(&self, player: &Player) {
        self.state.connection_lost(&player.client.outbox, self.now);
    }

    pub(super) fn wait(&mut self, time: Duration) {
        self.now += time;
        self.state.tick(self.now);
    }

    /// See [`crate::rules::Game::make_broke`].
    pub(super) fn make_broke(&self, player: &Player) {
        self.state.make_broke(player.client.id, self.now);
    }

    /// Players who just started a game together, with nothing left to read.
    /// The one whose turn it is comes first.
    pub(super) fn start_game<const N: usize>(&self) -> [Player; N] {
        let mut players: [Player; N] = std::array::from_fn(|_| self.connect("Player"));
        for player in &players {
            self.send(player, ClientMessage::JoinQueue { players: N });
        }
        sort_by_turn(&mut players);
        players
    }
}

/// Moves the player whose turn it is to the front, and leaves nothing to read.
pub(super) fn sort_by_turn(players: &mut [Player]) {
    let first = players[0].state().current_player;
    let seat = players.iter().position(|p| p.client.id == first).unwrap();
    players.rotate_left(seat);
    for player in players {
        player.read();
    }
}

impl Player {
    pub(super) fn read(&mut self) -> Vec<ServerMessage> {
        std::iter::from_fn(|| self.lines.try_recv().ok())
            .map(|line| decode(&line).unwrap())
            .collect()
    }

    /// The latest state of the game, out of the unread messages.
    pub(super) fn state(&mut self) -> GameSnapshot {
        let mut states = self.read().into_iter().filter_map(|message| match message {
            ServerMessage::GameJoined { state } | ServerMessage::GameUpdated { state, .. } => {
                Some(state)
            }
            _ => None,
        });
        states.next_back().expect("no game state received")
    }

    /// Everything that happened in the game, out of the unread messages.
    fn events(&mut self) -> Vec<GameEvent> {
        let messages = self.read().into_iter();
        messages
            .filter_map(|message| match message {
                ServerMessage::GameUpdated { events, .. } => Some(events),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

pub(super) fn limits() -> TimeLimits {
    TimeLimits::default()
}

pub(super) fn rejected(reason: Rejection) -> [ServerMessage; 1] {
    [ServerMessage::Rejected { reason }]
}

#[test]
fn saying_hello_does_not_join_the_queue() {
    let world = World::new();
    let mut ann = world.connect("Ann");
    assert_eq!(
        ann.read(),
        [ServerMessage::Welcome {
            player: ann.client.id,
            token: ann.client.token
        }]
    );
    assert_eq!(world.state.counts(), (0, 0));
}

#[test]
fn the_queue_is_announced_until_the_game_starts() {
    let world = World::new();
    let [mut ann, mut bob, mut cid] = ["Ann", "Bob", "Cid"].map(|name| world.connect(name));
    for player in [&mut ann, &mut bob, &mut cid] {
        player.read();
    }
    let status = |waiting| ServerMessage::QueueStatus {
        waiting,
        players: 3,
    };

    world.send(&ann, ClientMessage::JoinQueue { players: 3 });
    world.send(&bob, ClientMessage::JoinQueue { players: 3 });
    world.send(&bob, ClientMessage::StopWaiting);
    assert_eq!(ann.read(), [status(1), status(2), status(1)]);
    assert_eq!(bob.read(), [status(2), ServerMessage::WaitingStopped]);

    world.send(&bob, ClientMessage::JoinQueue { players: 3 });
    world.send(&cid, ClientMessage::JoinQueue { players: 3 });
    let state = cid.state();
    let names: Vec<_> = state.players.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ann", "Bob", "Cid"]);
    assert!(state.players.iter().all(|p| p.money == 1500));
    assert_eq!(state.board.len(), 40);
    assert_eq!(state.phase, Phase::AwaitingRoll);
    assert_eq!(state.time_left_ms, limits().turn.as_millis() as u64);
    assert_eq!(world.state.counts(), (0, 1));
}

#[test]
fn players_are_matched_by_the_number_they_asked_for() {
    let world = World::new();
    let players: Vec<_> = (0..4).map(|_| world.connect("Player")).collect();
    for (player, wanted) in players.iter().zip([2, 3, 3, 2]) {
        world.send(player, ClientMessage::JoinQueue { players: wanted });
    }
    assert_eq!(world.state.counts(), (2, 1));
}

#[test]
fn everyone_gets_a_game_however_fast_they_join() {
    let world = World::new();
    for _ in 0..9 {
        let player = world.connect("Player");
        world.send(&player, ClientMessage::JoinQueue { players: 2 });
    }
    assert_eq!(world.state.counts(), (1, 4));
}

#[test]
fn any_player_can_start() {
    let mut starters = HashSet::new();
    for _ in 0..200 {
        let world = World::new();
        let mut ann = world.connect("Ann");
        let bob = world.connect("Bob");
        for player in [&ann, &bob] {
            world.send(player, ClientMessage::JoinQueue { players: 2 });
        }
        starters.insert(ann.state().current_player == ann.client.id);
    }
    assert_eq!(starters.len(), 2);
}

#[test]
fn messages_that_make_no_sense_are_rejected() {
    let world = World::new();
    let mut ann = world.connect("Ann");
    ann.read();
    for players in [0, 1, 7] {
        world.send(&ann, ClientMessage::JoinQueue { players });
        assert_eq!(ann.read(), rejected(Rejection::InvalidPlayerCount));
    }
    for message in [
        ClientMessage::Roll,
        ClientMessage::Buy,
        ClientMessage::Decline,
        ClientMessage::Rematch,
    ] {
        world.send(&ann, message);
        assert_eq!(ann.read(), rejected(Rejection::NotInGame));
    }
    world.send(&ann, ClientMessage::JoinQueue { players: 3 });
    ann.read();
    world.send(&ann, ClientMessage::JoinQueue { players: 2 });
    assert_eq!(ann.read(), rejected(Rejection::AlreadyInQueue));
    assert_eq!(world.state.counts(), (1, 0));
}

#[test]
fn refused_actions_are_only_answered_to_whoever_sent_them() {
    let world = World::new();
    let [mut current, mut other] = world.start_game();
    world.send(&other, ClientMessage::Roll);
    assert_eq!(other.read(), rejected(Rejection::NotYourTurn));
    world.send(&current, ClientMessage::Buy);
    assert_eq!(current.read(), rejected(Rejection::NotNow));
    world.send(&current, ClientMessage::Rematch);
    assert_eq!(current.read(), rejected(Rejection::NotNow));
    world.send(&current, ClientMessage::JoinQueue { players: 2 });
    assert_eq!(current.read(), rejected(Rejection::AlreadyInGame));
    assert_eq!(other.read(), []);
}

#[test]
fn actions_are_sent_to_everyone_with_the_new_state() {
    let world = World::new();
    let [mut current, mut other] = world.start_game();
    world.send(&current, ClientMessage::Roll);
    let messages = current.read();
    assert_eq!(messages, other.read());
    let [ServerMessage::GameUpdated { events, state }] = &messages[..] else {
        panic!("expected a single update, got {messages:?}");
    };
    let player = current.client.id;
    assert!(matches!(events[0], GameEvent::DiceRolled { player: p, .. } if p == player));
    assert!(matches!(events[1], GameEvent::Moved { player: p, .. } if p == player));
    // A card may have moved them on.
    let mut positions = events.iter().rev().filter_map(|event| match event {
        GameEvent::Moved { position, .. } => Some(*position),
        GameEvent::SentToJail { .. } => Some(10),
        _ => None,
    });
    let position = state.player(player).unwrap().position;
    assert_eq!(positions.next(), Some(position));
}

#[test]
fn games_do_not_affect_each_other() {
    let world = World::new();
    let [ann, _bob] = world.start_game();
    let [cid, mut dee] = world.start_game();
    world.send(&ann, ClientMessage::LeaveGame);
    assert_eq!(dee.read(), []);
    world.send(&cid, ClientMessage::Roll);
    assert!(!dee.events().is_empty());
    assert_eq!(world.state.counts(), (0, 1));
}

#[test]
fn leaving_is_final_and_frees_the_player() {
    let world = World::new();
    let [mut ann, mut bob, cid] = world.start_game();
    world.send(&ann, ClientMessage::LeaveGame);
    assert_eq!(ann.read(), [ServerMessage::GameLeft]);
    assert_eq!(
        bob.events(),
        [
            GameEvent::PlayerLeft {
                player: ann.client.id
            },
            GameEvent::TurnStarted {
                player: bob.client.id
            },
        ]
    );
    // Their token does not bring them back, and they can play elsewhere.
    let mut back = world.connect_with("Ann", Some(ann.client.token));
    assert_ne!(back.client.id, ann.client.id);
    assert_eq!(back.read().len(), 1);
    world.send(&ann, ClientMessage::JoinQueue { players: 2 });
    assert_eq!(world.state.counts(), (1, 1));

    world.send(&cid, ClientMessage::LeaveGame);
    let winner = bob.client.id;
    let messages = bob.read();
    assert!(matches!(
        &messages[..],
        [
            ServerMessage::GameUpdated { state, .. },
            ServerMessage::RematchStatus { ready: 0, players: 1 },
        ] if state.phase == Phase::Over { winner }
    ));
    assert_eq!(world.state.counts(), (1, 0));
    world.send(&bob, ClientMessage::JoinQueue { players: 2 });
    assert_eq!(world.state.counts(), (0, 1));
}

#[test]
fn leaving_is_always_confirmed() {
    let world = World::new();
    let mut ann = world.connect("Ann");
    ann.read();
    world.send(&ann, ClientMessage::StopWaiting);
    world.send(&ann, ClientMessage::LeaveGame);
    let confirmations = [ServerMessage::WaitingStopped, ServerMessage::GameLeft];
    assert_eq!(ann.read(), confirmations);
}

/// Happens when the last player joins just before the message arrives.
#[test]
fn leaving_the_queue_too_late_does_not_hide_the_game() {
    let world = World::new();
    let [mut ann, mut bob] = ["Ann", "Bob"].map(|name| world.connect(name));
    world.send(&ann, ClientMessage::JoinQueue { players: 2 });
    world.send(&bob, ClientMessage::JoinQueue { players: 2 });
    ann.read();
    world.send(&ann, ClientMessage::StopWaiting);
    assert_eq!(ann.read(), rejected(Rejection::AlreadyInGame));
    assert!(bob.state().players.iter().all(|player| !player.is_out));
}

#[test]
fn a_lost_connection_leaves_the_queue() {
    let world = World::new();
    let ann = world.connect("Ann");
    world.send(&ann, ClientMessage::JoinQueue { players: 2 });
    world.disconnect(&ann);
    assert_eq!(world.state.counts(), (0, 0));
}

#[test]
fn a_player_can_reconnect_to_their_game() {
    let mut world = World::new();
    let [ann, mut bob] = world.start_game();
    let player = ann.client.id;
    world.disconnect(&ann);
    let messages = bob.read();
    let [ServerMessage::GameUpdated { events, state }] = &messages[..] else {
        panic!("expected a single update, got {messages:?}");
    };
    assert_eq!(events[..], [GameEvent::PlayerDisconnected { player }]);
    assert!(!state.player(player).unwrap().is_connected);
    assert!(!state.player(player).unwrap().is_out);

    world.wait(limits().reconnect / 2);
    let mut ann = world.connect_with("Ann", Some(ann.client.token));
    assert_eq!(ann.client.id, player);
    let messages = ann.read();
    assert!(matches!(messages[0], ServerMessage::Welcome { player: p, .. } if p == player));
    let ServerMessage::GameJoined { state } = &messages[1] else {
        panic!("expected the game, got {messages:?}");
    };
    assert!(state.player(player).unwrap().is_connected);
    assert!(state.time_left_ms <= limits().turn.as_millis() as u64 / 2);
    assert_eq!(bob.events(), [GameEvent::PlayerReconnected { player }]);

    // They are really back: time passing does not remove them any more.
    world.send(&ann, ClientMessage::Roll);
    assert!(!bob.events().is_empty());
    world.wait(limits().reconnect);
    assert_eq!(world.state.counts(), (0, 1));
}

#[test]
fn a_player_who_does_not_come_back_leaves_the_game() {
    let mut world = World::new();
    let [ann, mut bob] = world.start_game();
    let player = ann.client.id;
    world.disconnect(&ann);
    world.wait(limits().reconnect - Duration::from_millis(1));
    assert_eq!(world.state.counts(), (0, 1));
    bob.read();
    world.wait(Duration::from_millis(1));
    let winner = bob.client.id;
    assert_eq!(
        bob.events(),
        [
            GameEvent::PlayerLeft { player },
            GameEvent::GameOver { winner }
        ]
    );
    assert_eq!(world.state.counts(), (0, 0));
    let back = world.connect_with("Ann", Some(ann.client.token));
    assert_ne!(back.client.id, player);
}

#[test]
fn a_new_connection_replaces_one_that_still_looks_alive() {
    let world = World::new();
    let [old, _bob] = world.start_game();
    let new = world.connect_with("Ann", Some(old.client.token));
    assert_eq!(new.client.id, old.client.id);
    let closed = tokio_current_thread(async {
        tokio::time::timeout(Duration::from_secs(1), old.client.outbox.closed()).await
    });
    assert!(closed.is_ok(), "the old connection was not closed");
    // The end of the old connection must not affect the new one.
    world.disconnect(&old);
    let mut new = new;
    assert!(new.state().player(new.client.id).unwrap().is_connected);
}

fn tokio_current_thread<T>(future: impl std::future::Future<Output = T>) -> T {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime.enable_time().build().unwrap().block_on(future)
}

#[test]
fn a_game_everyone_left_is_dropped() {
    let mut world = World::new();
    let [ann, bob, cid] = world.start_game();
    for player in [&ann, &bob, &cid] {
        world.disconnect(player);
    }
    assert_eq!(world.state.counts(), (0, 1));
    world.wait(limits().reconnect);
    assert_eq!(world.state.counts(), (0, 0));
}

#[test]
fn the_server_plays_for_whoever_takes_too_long() {
    let mut world = World::new();
    let [slow, mut other] = world.start_game();
    let player = slow.client.id;
    world.wait(limits().turn - Duration::from_millis(1));
    assert_eq!(other.read(), []);
    world.wait(Duration::from_millis(1));
    let messages = other.read();
    let [ServerMessage::GameUpdated { events, state }] = &messages[..] else {
        panic!("expected a single update, got {messages:?}");
    };
    assert_eq!(events[0], GameEvent::TurnTimedOut { player });
    assert!(matches!(events[1], GameEvent::DiceRolled { .. }));
    assert_eq!(state.time_left_ms, limits().turn.as_millis() as u64);

    // The next decision gets its full time again.
    world.wait(limits().turn - Duration::from_millis(1));
    assert_eq!(other.read(), []);
}

#[test]
fn the_clock_is_not_reset_by_others_connecting() {
    let mut world = World::new();
    let [_slow, other, mut cid] = world.start_game();
    world.wait(limits().turn / 2);
    world.disconnect(&other);
    let _other = world.connect_with("Other", Some(other.client.token));
    assert_eq!(
        cid.state().time_left_ms,
        limits().turn.as_millis() as u64 / 2
    );
}

/// Players whose game just reached its first auction, with nothing left to read.
fn start_auction<const N: usize>(world: &World) -> [Player; N] {
    let mut players: [Player; N] = world.start_game();
    for _ in 0..1000 {
        for player in &players {
            world.send(player, ClientMessage::Roll);
            world.send(player, ClientMessage::Decline);
        }
        let mut messages = players[0].read().into_iter();
        let is_auction = |m| {
            matches!(m, ServerMessage::GameUpdated { state, .. }
                if matches!(state.phase, Phase::Auction { .. }))
        };
        if messages.any(is_auction) {
            for player in &mut players {
                player.read();
            }
            return players;
        }
    }
    panic!("nobody landed on anything");
}

#[test]
fn an_auction_nobody_bids_in_ends_by_itself() {
    let mut world = World::new();
    let [mut ann, _bob] = start_auction(&world);
    world.wait(limits().auction - Duration::from_millis(1));
    assert_eq!(ann.read(), []);
    world.wait(Duration::from_millis(1));
    let events = ann.events();
    assert!(matches!(events[0], GameEvent::AuctionFailed { .. }));
    assert!(matches!(events[1], GameEvent::TurnStarted { .. }));
}

#[test]
fn every_bid_leaves_enough_time_to_answer() {
    let mut world = World::new();
    let [ann, mut bob, cid] = start_auction(&world);
    // An early bid doesn't shorten the auction.
    world.send(&ann, ClientMessage::Bid { amount: 10 });
    assert_eq!(
        bob.state().time_left_ms,
        limits().auction.as_millis() as u64
    );
    world.wait(limits().auction - Duration::from_millis(1));
    world.send(&cid, ClientMessage::Bid { amount: 20 });
    assert_eq!(bob.state().time_left_ms, limits().bid.as_millis() as u64);
    world.wait(limits().bid);
    let winner = cid.client.id;
    let events = bob.events();
    assert!(matches!(
        events[0],
        GameEvent::AuctionWon { player, amount: 20, .. } if player == winner
    ));
}

#[test]
fn a_trade_leaves_enough_time_to_answer() {
    let mut world = World::new();
    let [ann, mut bob] = world.start_game();
    world.wait(limits().turn - Duration::from_millis(1));
    let give = TradeItems {
        money: 100,
        ..Default::default()
    };
    let offer = ClientMessage::OfferTrade {
        to: bob.client.id,
        give,
        take: TradeItems {
            money: 50,
            ..Default::default()
        },
    };
    world.send(&ann, offer);
    let state = bob.state();
    assert_eq!(state.time_left_ms, limits().trade.as_millis() as u64);
    let id = state.trade.unwrap().id;
    world.send(&bob, ClientMessage::AnswerTrade { id, accept: true });
    let state = bob.state();
    assert_eq!(state.trade, None);
    assert_eq!(state.player(bob.client.id).unwrap().money, 1550);
    assert_eq!(state.player(ann.client.id).unwrap().money, 1450);
}

/// Two players whose game ended with a bankruptcy, so that both are still here.
pub(super) fn finished_game(world: &World) -> [Player; 2] {
    let mut players = world.start_game();
    finish_game(world, &mut players);
    players
}

/// Plays until the second player is bankrupt, and leaves nothing to read. It has
/// to be the first player's turn.
pub(super) fn finish_game(world: &World, [rich, poor]: &mut [Player; 2]) {
    #[cfg(debug_assertions)] // Only makes it faster. Release builds don't have it.
    world.send(rich, ClientMessage::DebugTakeAllProperties);
    for _ in 0..10_000 {
        world.make_broke(poor);
        for player in [&*rich, &*poor] {
            world.send(player, ClientMessage::Roll);
            world.send(player, ClientMessage::Decline);
        }
        for player in [&*rich, &*poor] {
            world.send(player, ClientMessage::PassAuction);
        }
        rich.read();
        let is_over = |m: &ServerMessage| matches!(m, ServerMessage::RematchStatus { .. });
        if poor.read().iter().any(is_over) {
            return;
        }
    }
    panic!("nobody went bankrupt");
}

#[test]
fn a_rematch_starts_once_everyone_still_here_wants_it() {
    let world = World::new();
    let [mut bob, mut cid] = finished_game(&world);
    world.send(&bob, ClientMessage::Roll);
    assert_eq!(bob.read(), rejected(Rejection::GameOver));

    world.send(&bob, ClientMessage::Rematch);
    world.send(&bob, ClientMessage::Rematch);
    let status = ServerMessage::RematchStatus {
        ready: 1,
        players: 2,
    };
    assert_eq!(cid.read(), [status.clone(), status]);
    world.send(&cid, ClientMessage::Rematch);
    let state = bob.state();
    assert_eq!(state.players.len(), 2);
    assert!(state.players.iter().all(|p| p.money == 1500 && !p.is_out));
    assert_eq!(state.phase, Phase::AwaitingRoll);
    assert_eq!(world.state.counts(), (0, 1));
}

#[test]
fn there_is_no_rematch_once_the_other_player_is_gone() {
    for leave in [
        |world: &World, player: &Player| world.send(player, ClientMessage::LeaveGame),
        |world: &World, player: &Player| world.disconnect(player),
        |world: &World, player: &Player| {
            world.send(player, ClientMessage::JoinQueue { players: 4 })
        },
    ] {
        let world = World::new();
        let [mut bob, cid] = finished_game(&world);
        world.send(&bob, ClientMessage::Rematch);
        bob.read();
        leave(&world, &cid);
        let status = ServerMessage::RematchStatus {
            ready: 1,
            players: 1,
        };
        assert_eq!(bob.read(), [status]);
        assert_eq!(world.state.counts().1, 0);
        world.send(&bob, ClientMessage::Rematch);
        assert_eq!(bob.read(), rejected(Rejection::NotInGame));
    }
}
