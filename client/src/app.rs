//! Puts the game together. Tests use the same parts as the program.

use crate::communication::{MessageSender, NetworkReceiver};
use crate::display;
use crate::game_state::GamesState;
use crate::screens::{self, add_camera, GameStateEnum};
use crate::ui::toast::ToastCount;
use crate::ui::{buttons, fonts, live, sounds, theme};
use bevy::prelude::*;
use bevy::window::WindowResizeConstraints;

pub(crate) fn window() -> WindowPlugin {
    WindowPlugin {
        primary_window: Some(Window {
            title: "Monypolo".to_owned(),
            // Texts become too small to read below this.
            resize_constraints: WindowResizeConstraints {
                min_width: 960.0,
                min_height: 540.0,
                ..default()
            },
            ..default()
        }),
        ..default()
    }
}

/// Adds the game to an app that already has Bevy's own plugins.
pub(crate) fn add_game(
    app: &mut App,
    state: GamesState,
    receiver: NetworkReceiver,
    sender: MessageSender,
) {
    app.add_plugins(fonts::font_plugin)
        .add_plugins(display::display_plugin)
        .init_state::<GameStateEnum>()
        .insert_resource(state)
        .insert_resource(receiver)
        .insert_resource(sender)
        .insert_resource(ToastCount(0))
        .insert_resource(ClearColor(theme::COLOR_BACKGROUND))
        .add_systems(Startup, add_camera)
        .add_systems(Update, buttons::button_color_system)
        .add_plugins(live::live_plugin)
        .add_plugins(sounds::sound_plugin)
        .add_plugins(screens::menu::menu_plugin)
        .add_plugins(screens::board::game_plugin);
}
