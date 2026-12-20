//! The client without a window, for tests: server messages, clicks and keys go
//! in, entities and messages to the server come out.

use crate::communication::{MessageSender, NetworkEvent, NetworkReceiver};
use crate::game_state::GamesState;
use crate::screens::{board, menu, GameStateEnum};
use crate::ui::live::live_plugin;
use crate::ui::tile_card::tile_click_system;
use crate::ui::toast::ToastCount;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::{ButtonState, InputPlugin};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::text::TextIterScratch;
use bevy::time::TimeUpdateStrategy;
use shared::maps::map1::MAP1;
use shared::protocol::{ClientMessage, GameSnapshot, Phase, PlayerSnapshot, ServerMessage};
use std::time::Duration;
use uuid::Uuid;

const FRAME: Duration = Duration::from_millis(50);

pub(crate) struct Client {
    pub(crate) app: App,
    server: async_channel::Sender<NetworkEvent>,
    sent: async_channel::Receiver<ClientMessage>,
    pub(crate) me: Uuid,
    pub(crate) other: Uuid,
}

impl Client {
    /// In the menu, and not known to the server yet.
    pub(crate) fn nameless() -> Self {
        let (server, receiver) = async_channel::unbounded();
        let (sender, sent) = async_channel::unbounded();
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            StatesPlugin,
            InputPlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<Mesh>()
        .init_asset::<ColorMaterial>()
        .init_state::<GameStateEnum>()
        .init_resource::<GamesState>()
        .init_resource::<ToastCount>()
        .init_resource::<UiScale>()
        .init_resource::<TextIterScratch>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .insert_resource(NetworkReceiver(receiver))
        .insert_resource(MessageSender(sender))
        .add_plugins((live_plugin, menu::menu_plugin, board::game_plugin));
        app.update();
        Client {
            app,
            server,
            sent,
            me: Uuid::new_v4(),
            other: Uuid::new_v4(),
        }
    }

    /// In the menu, with a name.
    pub(crate) fn new() -> Self {
        let mut client = Client::nameless();
        client.welcome(client.me);
        client
    }

    pub(crate) fn in_game() -> Self {
        let mut client = Client::new();
        let state = client.snapshot();
        client.receive(ServerMessage::GameJoined { state });
        client
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.app.update();
        }
    }

    pub(crate) fn wait(&mut self, seconds: f32) {
        self.frames((seconds / FRAME.as_secs_f32()).ceil() as usize);
    }

    pub(crate) fn network(&mut self, event: NetworkEvent) {
        self.server.try_send(event).unwrap();
        self.frames(2); // Screen changes apply on the next frame.
    }

    pub(crate) fn receive(&mut self, message: ServerMessage) {
        self.network(NetworkEvent::Received(Box::new(message)));
    }

    pub(crate) fn welcome(&mut self, player: Uuid) {
        let token = Uuid::new_v4();
        self.receive(ServerMessage::Welcome { player, token });
    }

    /// Receives the current state of the game with a change.
    pub(crate) fn update(&mut self, change: impl FnOnce(&mut GameSnapshot)) {
        let mut state = self.state().game.clone().unwrap();
        change(&mut state);
        let events = vec![];
        self.receive(ServerMessage::GameUpdated { events, state });
    }

    /// A new game of two players, in which it is this player's turn.
    pub(crate) fn snapshot(&self) -> GameSnapshot {
        let player = |id, name: &str| PlayerSnapshot {
            id,
            name: name.to_owned(),
            money: 1234,
            position: 0,
            jail_turns: 0,
            jail_cards: 0,
            is_out: false,
            is_connected: true,
        };
        GameSnapshot {
            players: vec![player(self.me, "Me"), player(self.other, "Other")],
            board: MAP1.clone(),
            current_player: self.me,
            phase: Phase::AwaitingRoll,
            trade: None,
            trades_left: 3,
            time_left_ms: 60_000,
        }
    }

    pub(crate) fn state(&self) -> &GamesState {
        self.app.world().resource::<GamesState>()
    }

    pub(crate) fn screen(&self) -> GameStateEnum {
        *self.app.world().resource::<State<GameStateEnum>>().get()
    }

    /// The messages to the server since the last time.
    pub(crate) fn sent(&self) -> Vec<ClientMessage> {
        std::iter::from_fn(|| self.sent.try_recv().ok()).collect()
    }

    /// Presses a key for one frame. `text` is what it types.
    pub(crate) fn press(&mut self, key_code: KeyCode, logical_key: Key) {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            let text = match &logical_key {
                Key::Character(text) => Some(text.clone()),
                _ => None,
            };
            self.app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: logical_key.clone(),
                state,
                text,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            self.frames(1);
        }
    }

    /// Presses the button with this label, which has to be on screen.
    pub(crate) fn click(&mut self, label: &str) {
        let world = self.app.world_mut();
        let mut buttons = world.query_filtered::<(Entity, &Name), With<Button>>();
        let button = buttons
            .iter(world)
            .find(|(entity, name)| name.as_str() == label && is_shown(world, *entity))
            .map(|(entity, _)| entity)
            .unwrap_or_else(|| panic!("there is no button {label:?}"));
        for interaction in [Interaction::Pressed, Interaction::None] {
            if let Ok(mut entity) = self.app.world_mut().get_entity_mut(button) {
                entity.insert(interaction);
            }
            self.frames(2);
        }
    }

    /// Clicks a tile of the board. Without a window there is no mouse, so it is
    /// put there for the one system that looks for it.
    pub(crate) fn click_tile(&mut self, position: usize) {
        let world = self.app.world_mut();
        world.resource_mut::<GamesState>().hovered_tile = Some(position);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        world.run_system_cached(tile_click_system).unwrap();
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();
        world.resource_mut::<GamesState>().hovered_tile = None;
        self.frames(2);
    }

    /// Whether there is a button with this name on screen.
    pub(crate) fn has_button(&mut self, name: &str) -> bool {
        let world = self.app.world_mut();
        let mut buttons = world.query_filtered::<(Entity, &Name), With<Button>>();
        let mut buttons = buttons.iter(world);
        buttons.any(|(entity, n)| n.as_str() == name && is_shown(world, entity))
    }

    /// The texts of the interface that are on screen.
    pub(crate) fn texts(&mut self) -> Vec<String> {
        let world = self.app.world_mut();
        let mut texts = world.query::<(Entity, &Text)>();
        texts
            .iter(world)
            .filter(|(entity, text)| !text.0.is_empty() && is_shown(world, *entity))
            .map(|(_, text)| text.0.clone())
            .collect()
    }

    pub(crate) fn shows(&mut self, text: &str) -> bool {
        self.texts().iter().any(|shown| shown == text)
    }

    /// How many entities have a name that starts like this.
    pub(crate) fn named(&mut self, name: &str) -> usize {
        let mut names = self.app.world_mut().query::<&Name>();
        let names = names.iter(self.app.world());
        names.filter(|n| n.as_str().starts_with(name)).count()
    }
}

/// Whether neither the node nor anything it is in is hidden.
fn is_shown(world: &World, entity: Entity) -> bool {
    let is_hidden = world
        .get::<Node>(entity)
        .is_some_and(|node| node.display == Display::None);
    !is_hidden
        && world
            .get::<ChildOf>(entity)
            .is_none_or(|parent| is_shown(world, parent.parent()))
}
