//! The client without a window, for tests: server messages, clicks and keys go
//! in, entities and messages to the server come out.

use crate::app::{add_game, window};
use crate::communication::{channels, start_network, Login, NetworkEnd, NetworkEvent};
use crate::game_state::GamesState;
use crate::saved::SaveFile;
use crate::screens::GameStateEnum;
use crate::ui::tile_card::tile_click_system;
use bevy::app::{PluginsState, TerminalCtrlCHandlerPlugin};
use bevy::audio::AudioPlugin;
use bevy::camera::RenderTarget;
use bevy::gilrs::GilrsPlugin;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseButtonInput;
use bevy::input::{ButtonState, InputPlugin};
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::settings::WgpuSettings;
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::render::RenderPlugin;
use bevy::state::app::StatesPlugin;
use bevy::tasks::tick_global_task_pools_on_main_thread;
use bevy::text::TextIterScratch;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiGlobalTransform;
use bevy::window::{WindowRef, WindowResized, WindowResolution};
use bevy::winit::WinitPlugin;
use shared::maps::map1::MAP1;
use shared::protocol::{
    ClientMessage, GameSnapshot, Phase, PlayerSnapshot, ServerMessage, DEFAULT_ADDRESS,
};
use std::time::Duration;
use uuid::Uuid;

/// The size of the window.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FRAME: Duration = Duration::from_millis(50);

pub(crate) struct Client {
    pub(crate) app: App,
    /// To play the server that the player chose last.
    server: async_channel::Sender<NetworkEvent>,
    network: NetworkEnd,
    logins: Vec<Login>,
    pub(crate) me: Uuid,
    pub(crate) other: Uuid,
}

impl Client {
    /// In the menu, and not known to the server yet.
    pub(crate) fn nameless() -> Self {
        Client::start(Client::app(), None)
    }

    /// Like [`Client::nameless`], but with a connection to a real server. It has
    /// to be given the time to answer.
    pub(crate) fn connected_to(address: String) -> Self {
        Client::remembering(SaveFile::open(None), Some(address))
    }

    /// Like [`Client::connected_to`], with what is in this file from the last
    /// time. That may already lead back into a game.
    pub(crate) fn remembering(file: SaveFile, address: Option<String>) -> Self {
        Client::start(Client::app(), Some((file, address)))
    }

    /// Like [`Client::nameless`], but it can be heard. This needs speakers.
    pub(crate) fn with_sound() -> Self {
        let mut app = Client::app();
        app.add_plugins(AudioPlugin::default());
        Client::start(app, None)
    }

    /// The least that the game needs to run.
    fn app() -> App {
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
        .init_resource::<UiScale>()
        .init_resource::<TextIterScratch>();
        app
    }

    /// Like [`Client::nameless`], but with everything that players get: there is
    /// a window with a layout and a mouse. It is slower, and only exists in
    /// memory: nothing is drawn, so it needs neither a screen nor a graphics card.
    pub(crate) fn in_window() -> Self {
        let no_graphics = WgpuSettings {
            backends: None,
            ..default()
        };
        Client::with_graphics(no_graphics, None)
    }

    /// Like [`Client::in_window`], but it is possible to take pictures. This
    /// needs a graphics driver.
    pub(crate) fn with_pictures() -> Self {
        Client::with_graphics(WgpuSettings::default(), None)
    }

    /// Like [`Client::with_pictures`], with a connection to a real server.
    pub(crate) fn with_pictures_connected_to(address: String) -> Self {
        let network = (SaveFile::open(None), Some(address));
        Client::with_graphics(WgpuSettings::default(), Some(network))
    }

    /// What the player sees now.
    pub(crate) fn take_picture(&mut self) -> Image {
        let world = self.app.world_mut();
        let format = TextureFormat::Rgba8UnormSrgb;
        let image = Image::new_target_texture(WIDTH, HEIGHT, format, None);
        let image = world.resource_mut::<Assets<Image>>().add(image);
        let mut cameras = world.query_filtered::<Entity, With<Camera2d>>();
        let camera = cameras.single(world).unwrap();
        let target = RenderTarget::Image(image.clone().into());
        // The interface is only drawn for windows otherwise.
        world.entity_mut(camera).insert((target, IsDefaultUiCamera));
        self.frames(2);

        let (sender, pictures) = std::sync::mpsc::channel();
        let world = self.app.world_mut();
        let save = move |picture: On<ScreenshotCaptured>| {
            sender.send(picture.image.clone()).unwrap();
        };
        world.spawn(Screenshot::image(image)).observe(save);
        for _ in 0..100 {
            self.app.update();
            if let Ok(picture) = pictures.try_recv() {
                // Back to the window, where the mouse is.
                let world = self.app.world_mut();
                let mut camera = world.entity_mut(camera);
                camera.insert(RenderTarget::Window(WindowRef::Primary));
                camera.remove::<IsDefaultUiCamera>();
                self.frames(2);
                return picture;
            }
        }
        panic!("the picture was never taken");
    }

    fn with_graphics(settings: WgpuSettings, network: Option<(SaveFile, Option<String>)>) -> Self {
        let mut window_plugin = window();
        let window = window_plugin.primary_window.as_mut().unwrap();
        window.resolution = WindowResolution::new(WIDTH, HEIGHT);
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(window_plugin)
                .set(RenderPlugin {
                    render_creation: settings.into(),
                    // Otherwise things are missing until their shader is ready.
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                // Draws every frame right away instead of one later.
                .disable::<PipelinedRenderingPlugin>()
                .disable::<WinitPlugin>()
                .disable::<AudioPlugin>()
                .disable::<GilrsPlugin>()
                // These can only be set up once per process.
                .disable::<LogPlugin>()
                .disable::<TerminalCtrlCHandlerPlugin>(),
        );
        Client::start(app, network)
    }

    /// Without a network, the test plays the server.
    fn start(mut app: App, network: Option<(SaveFile, Option<String>)>) -> Self {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        let (mut receiver, sender, network_end) = channels();
        let login = Login {
            address: DEFAULT_ADDRESS.to_owned(),
            name: String::new(),
        };
        // So that there is a server to play right from the start.
        sender.connect(&mut receiver, login.clone());
        let server = network_end.visits.try_recv().unwrap().to_game;
        match network {
            Some((file, address)) => {
                let (state, receiver, sender) = start_network(file, address);
                add_game(&mut app, state, receiver, sender);
            }
            None => {
                let state = GamesState::before_login(login, false);
                add_game(&mut app, state, receiver, sender);
            }
        }
        while app.plugins_state() == PluginsState::Adding {
            tick_global_task_pools_on_main_thread(); // Until there are graphics.
        }
        app.finish();
        app.cleanup();
        app.update();
        Client {
            app,
            server,
            network: network_end,
            logins: vec![],
            me: Uuid::new_v4(),
            other: Uuid::new_v4(),
        }
    }

    /// In the menu, with a name.
    /// Welcomed by the server, under the name that the player typed.
    pub(crate) fn new() -> Self {
        let mut client = Client::nameless();
        client.sign_in();
        client
    }

    /// Types the name "Me", and gets welcomed by the server.
    pub(crate) fn sign_in(&mut self) {
        let mut state = self.app.world_mut().resource_mut::<GamesState>();
        state.local_name = "Me".to_owned();
        self.welcome(self.me);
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

    /// The servers that the player went to since the last time, and as who. The
    /// test plays the last one from then on.
    pub(crate) fn logins(&mut self) -> Vec<Login> {
        while let Ok(visit) = self.network.visits.try_recv() {
            self.server = visit.to_game;
            self.logins.push(visit.login);
        }
        std::mem::take(&mut self.logins)
    }

    pub(crate) fn network(&mut self, event: NetworkEvent) {
        self.logins = self.logins();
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
            is_computer: false,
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
        std::iter::from_fn(|| self.network.messages.try_recv().ok()).collect()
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
        if self.has_window() {
            let place = self.app.world().get::<UiGlobalTransform>(button);
            let center = place.unwrap().translation;
            self.click_at(center);
            return;
        }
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
        if self.has_window() {
            let center = self.tile_on_screen(position);
            self.click_at(center);
            return;
        }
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

    fn has_window(&mut self) -> bool {
        let world = self.app.world_mut();
        world.query::<&Window>().iter(world).next().is_some()
    }

    /// Does what happens when the player changes the size of the window.
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        let world = self.app.world_mut();
        let mut windows = world.query::<(Entity, &mut Window)>();
        let (window, mut settings) = windows.single_mut(world).unwrap();
        let (width, height) = (width as f32, height as f32);
        settings.resolution.set(width, height);
        world.write_message(WindowResized {
            window,
            width,
            height,
        });
        self.frames(3);
    }

    /// Where the middle of a tile is in the window.
    pub(crate) fn tile_on_screen(&mut self, position: usize) -> Vec2 {
        let world = self.app.world_mut();
        let name = format!("Tile_{position}");
        let mut tiles = world.query::<(&Name, &GlobalTransform)>();
        let tile = tiles.iter(world).find(|(n, _)| n.as_str() == name);
        let center = tile.expect("there is no such tile").1.translation();
        let mut cameras = world.query::<(&Camera, &GlobalTransform)>();
        let (camera, view) = cameras.single(world).unwrap();
        camera.world_to_viewport(view, center).unwrap()
    }

    /// Where the middle of the node with this name is in the window.
    pub(crate) fn place_of(&mut self, name: &str) -> Vec2 {
        let world = self.app.world_mut();
        let mut nodes = world.query::<(&Name, &UiGlobalTransform)>();
        let node = nodes.iter(world).find(|(n, _)| n.as_str() == name);
        node.expect("there is no such node").1.translation
    }

    /// Moves the mouse to this point in the window.
    pub(crate) fn point_at(&mut self, point: Vec2) {
        let world = self.app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(Some(point));
        self.frames(2);
    }

    /// Clicks at this point in the window, and takes the mouse away again.
    pub(crate) fn click_at(&mut self, point: Vec2) {
        self.point_at(point);
        let world = self.app.world_mut();
        let mut windows = world.query_filtered::<Entity, With<Window>>();
        let window = windows.single(world).unwrap();
        for state in [ButtonState::Pressed, ButtonState::Released] {
            let button = MouseButton::Left;
            let click = MouseButtonInput {
                button,
                state,
                window,
            };
            self.app.world_mut().write_message(click);
            self.frames(2);
        }
        let world = self.app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.set_cursor_position(None);
        self.frames(2);
    }

    /// The names of all buttons on screen.
    pub(crate) fn buttons(&mut self) -> Vec<String> {
        let world = self.app.world_mut();
        let mut buttons = world.query_filtered::<(Entity, &Name), With<Button>>();
        buttons
            .iter(world)
            .filter(|(entity, _)| is_shown(world, *entity))
            .map(|(_, name)| name.to_string())
            .collect()
    }

    /// Whether there is a button with this name on screen.
    pub(crate) fn has_button(&mut self, name: &str) -> bool {
        self.buttons().iter().any(|button| button == name)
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
pub(crate) fn is_shown(world: &World, entity: Entity) -> bool {
    let is_hidden = world
        .get::<Node>(entity)
        .is_some_and(|node| node.display == Display::None)
        || world.get::<Visibility>(entity) == Some(&Visibility::Hidden);
    !is_hidden
        && world
            .get::<ChildOf>(entity)
            .is_none_or(|parent| is_shown(world, parent.parent()))
}
