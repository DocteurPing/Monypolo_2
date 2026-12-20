use super::*;
use crate::communication::{receive_messages, NetworkReceiver};
use crate::screens::board::TokenMove;
use crate::ui::scoreboard::scoreboard_system;
use bevy::state::app::StatesPlugin;
use shared::maps::map1::MAP1;
use shared::protocol::PlayerSnapshot;

/// The client without a window: messages go in, entities come out.
struct Client {
    app: App,
    server: async_channel::Sender<NetworkEvent>,
    me: Uuid,
    other: Uuid,
}

impl Client {
    fn new() -> Self {
        let (server, receiver) = async_channel::unbounded();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<GameStateEnum>()
            .init_resource::<GamesState>()
            .init_resource::<ToastCount>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<ColorMaterial>>()
            .insert_resource(NetworkReceiver(receiver))
            .add_systems(Update, (receive_messages, scoreboard_system).chain());
        let mut client = Client {
            app,
            server,
            me: Uuid::new_v4(),
            other: Uuid::new_v4(),
        };
        client.welcome(client.me);
        client
    }

    fn in_game() -> Self {
        let mut client = Client::new();
        let state = client.snapshot();
        client.receive(ServerMessage::GameJoined { state });
        client
    }

    fn network(&mut self, event: NetworkEvent) {
        self.server.try_send(event).unwrap();
        self.app.update();
        self.app.update(); // Screen changes apply on the next frame.
    }

    fn receive(&mut self, message: ServerMessage) {
        self.network(NetworkEvent::Received(message));
    }

    fn welcome(&mut self, player: Uuid) {
        let token = Uuid::new_v4();
        self.receive(ServerMessage::Welcome { player, token });
    }

    fn update(&mut self, change: impl FnOnce(&mut GameSnapshot)) {
        let mut state = self.state().game.clone().unwrap();
        change(&mut state);
        let events = vec![];
        self.receive(ServerMessage::GameUpdated { events, state });
    }

    fn snapshot(&self) -> GameSnapshot {
        let player = |id, name: &str| PlayerSnapshot {
            id,
            name: name.to_owned(),
            money: 1234,
            position: 0,
            jail_turns: 0,
            is_out: false,
            is_connected: true,
        };
        GameSnapshot {
            players: vec![player(self.me, "Me"), player(self.other, "Other")],
            board: MAP1.clone(),
            current_player: self.me,
            phase: Phase::AwaitingRoll,
            time_left_ms: 60_000,
        }
    }

    fn state(&self) -> &GamesState {
        self.app.world().resource::<GamesState>()
    }

    fn screen(&self) -> GameStateEnum {
        *self.app.world().resource::<State<GameStateEnum>>().get()
    }

    fn texts(&mut self) -> Vec<String> {
        let mut texts = self.app.world_mut().query::<&Text>();
        texts.iter(self.app.world()).map(|t| t.0.clone()).collect()
    }

    fn named(&mut self, name: &str) -> usize {
        let mut names = self.app.world_mut().query::<&Name>();
        let names = names.iter(self.app.world());
        names.filter(|n| n.as_str().starts_with(name)).count()
    }
}

#[test]
fn the_game_is_shown_as_the_server_describes_it() {
    let mut client = Client::in_game();
    assert_eq!(client.screen(), GameStateEnum::Game);
    assert_eq!(client.named("Tile_"), 40);
    assert_eq!(client.named("Player_"), 2);
    assert!(client.texts().contains(&"Me - $1234".to_owned()));
    assert!(client.state().can_roll());
}

#[test]
fn only_players_who_moved_are_animated() {
    let mut client = Client::in_game();
    client.update(|game| game.players[1].position = 7);
    let mut moves = client.app.world_mut().query::<(&Name, &TokenMove)>();
    let moved: Vec<_> = moves
        .iter(client.app.world())
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(moved, ["Player_1"]);
}

#[test]
fn rolling_is_only_possible_when_the_server_waits_for_it() {
    let mut client = Client::in_game();
    let other = client.other;
    client.update(|game| game.phase = Phase::AwaitingBuyDecision);
    assert!(!client.state().can_roll());
    client.update(|game| {
        game.phase = Phase::AwaitingRoll;
        game.current_player = other;
    });
    assert!(!client.state().can_roll());
}

#[test]
fn the_buy_prompt_follows_the_phase() {
    let mut client = Client::in_game();
    let other = client.other;
    client.update(|game| {
        game.players[0].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    assert!(client.texts().contains(&"Boardwalk".to_owned()));
    assert!(client.texts().contains(&"Price: $400".to_owned()));
    // For example because the time ran out.
    client.update(|game| {
        game.phase = Phase::AwaitingRoll;
        game.current_player = other;
    });
    assert!(!client.texts().contains(&"Boardwalk".to_owned()));
    client.update(|game| game.phase = Phase::AwaitingBuyDecision);
    assert_eq!(client.named("Buy"), 0, "someone else's decision");
}

#[test]
fn a_rejected_answer_brings_the_buy_prompt_back() {
    let mut client = Client::in_game();
    client.update(|game| {
        game.players[0].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    let mut state = client.app.world_mut().resource_mut::<GamesState>();
    let prompt = state.entities.buy_prompt.take().unwrap();
    client.app.world_mut().despawn(prompt);
    let reason = Rejection::CannotAfford;
    client.receive(ServerMessage::Rejected { reason });
    assert_eq!(client.named("Buy"), 1);
}

#[test]
fn owner_markers_follow_the_owner() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    client.update(|game| {
        game.board[1].set_owner(Some(me));
        game.board[3].set_owner(Some(me));
    });
    assert_eq!(client.named("OwnershipMarker"), 2);
    let marker = |client: &Client| client.state().entities.owner_markers[1].unwrap();
    let (owner, before) = marker(&client);
    assert_eq!(owner, me);
    client.update(|game| {
        game.board[1].set_owner(Some(other));
        game.board[3].set_owner(None);
    });
    assert_eq!(client.named("OwnershipMarker"), 1);
    let (owner, after) = marker(&client);
    assert_eq!(owner, other);
    assert_ne!(before, after);
}

#[test]
fn the_scoreboard_shows_who_is_in_jail_or_gone() {
    let mut client = Client::in_game();
    client.update(|game| game.players[0].jail_turns = 3);
    assert!(client.texts().contains(&"Me - $1234 (in jail)".to_owned()));
    client.update(|game| game.players[0].jail_turns = 0);
    assert!(client.texts().contains(&"Me - $1234".to_owned()));
    client.update(|game| game.players[1].is_connected = false);
    assert!(client
        .texts()
        .contains(&"Other - $1234 (offline)".to_owned()));
}

#[test]
fn a_rematch_replaces_the_finished_game() {
    let mut client = Client::in_game();
    let winner = client.other;
    client.update(|game| {
        game.board[1].set_owner(Some(winner));
        game.phase = Phase::Over { winner };
    });
    assert!(client.texts().contains(&"Other wins!".to_owned()));
    client.update(|_| {});
    assert_eq!(client.named("Rematch"), 1, "a single panel");

    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    assert!(!client.texts().contains(&"Other wins!".to_owned()));
    assert_eq!(client.named("Tile_"), 40);
    assert_eq!(client.named("Player_"), 2);
    assert_eq!(client.named("OwnershipMarker"), 0);
    assert_eq!(client.named("Scoreboard_"), 0);
    assert!(client.state().can_roll());
}

#[test]
fn leaving_goes_back_to_an_empty_menu() {
    let mut client = Client::in_game();
    client.receive(ServerMessage::GameLeft);
    assert_eq!(client.screen(), GameStateEnum::Menu);
    for name in ["Tile_", "Player_", "Scoreboard"] {
        assert_eq!(client.named(name), 0);
    }
    assert!(client.state().game.is_none());
    assert_eq!(client.state().id, client.me);
}

#[test]
fn the_game_goes_on_after_reconnecting_to_it() {
    let mut client = Client::in_game();
    client.network(NetworkEvent::Disconnected);
    assert!(!client.state().can_roll());
    assert!(client.state().game.is_some());
    client.network(NetworkEvent::Connected);
    client.welcome(client.me);
    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    assert_eq!(client.screen(), GameStateEnum::Game);
    assert_eq!(client.named("Tile_"), 40);
    assert!(client.state().can_roll());
}

#[test]
fn a_game_that_is_gone_after_reconnecting_is_left() {
    let mut client = Client::in_game();
    client.network(NetworkEvent::Disconnected);
    client.network(NetworkEvent::Connected);
    let id = Uuid::new_v4();
    client.welcome(id);
    assert_eq!(client.screen(), GameStateEnum::Menu);
    assert!(client.state().game.is_none());
    assert_eq!(client.state().id, id);
}

#[test]
fn failed_attempts_to_connect_are_only_mentioned_once() {
    let mut client = Client::new();
    for _ in 0..3 {
        client.network(NetworkEvent::Disconnected);
    }
    let texts = client.texts();
    let offline = texts.iter().filter(|text| text.contains("retrying"));
    assert_eq!(offline.count(), 1);
}
