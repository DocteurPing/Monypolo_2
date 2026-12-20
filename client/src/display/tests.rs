use super::*;
use bevy::window::{ExitCondition, Monitor, PrimaryWindow};

/// A game with a window on a monitor, linked in the same way as by Bevy.
struct Game {
    app: App,
    window: Entity,
    monitor: Entity,
}

impl Game {
    fn new(has_our_plugin: bool) -> Self {
        let mut app = App::new();
        let windows = WindowPlugin::default();
        assert!(matches!(windows.exit_condition, ExitCondition::OnAllClosed));
        app.add_plugins((MinimalPlugins, windows));
        if has_our_plugin {
            app.add_plugins(display_plugin);
        }
        let world = app.world_mut();
        let window = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .unwrap();
        let mut game = Game {
            app,
            window,
            monitor: Entity::PLACEHOLDER,
        };
        game.connect();
        game
    }

    /// Adds a monitor and puts the window on it.
    fn connect(&mut self) {
        let world = self.app.world_mut();
        self.monitor = world.spawn(monitor()).id();
        let link = OnMonitor(self.monitor);
        world.commands().entity(self.window).insert(link);
        world.flush();
        self.app.update();
    }

    fn disconnect(&mut self) {
        self.app.world_mut().despawn(self.monitor);
        self.app.update();
    }

    fn has_window(&self) -> bool {
        self.app.world().get_entity(self.window).is_ok()
    }
}

fn monitor() -> Monitor {
    Monitor {
        name: None,
        physical_height: 1080,
        physical_width: 1920,
        physical_position: IVec2::ZERO,
        refresh_rate_millihertz: None,
        scale_factor: 1.0,
        video_modes: vec![],
    }
}

#[test]
fn the_game_goes_on_when_the_display_goes_away_and_comes_back() {
    let mut game = Game::new(true);
    for _ in 0..3 {
        game.disconnect();
        assert!(game.has_window());
        assert_eq!(game.app.should_exit(), None);
        game.connect();
    }
}

#[test]
fn closing_the_window_still_quits() {
    let mut game = Game::new(true);
    game.app.world_mut().despawn(game.window);
    game.app.update();
    assert_eq!(game.app.should_exit(), Some(AppExit::Success));
}

#[test]
fn bevy_alone_would_quit() {
    // Once this fails, Bevy keeps the window itself and the plugin can go.
    let mut game = Game::new(false);
    game.disconnect();
    assert!(!game.has_window());
    assert_eq!(game.app.should_exit(), Some(AppExit::Success));
}
