// Keeps Windows from opening a console window next to the game.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod communication;
mod descriptions;
mod display;
mod game_state;
mod helpers;
#[cfg(debug_assertions)]
mod inspector;
mod screens;
#[cfg(test)]
mod test_client;
mod tools;
mod trade_draft;
mod ui;

use crate::communication::start_network;
use crate::game_state::GamesState;
use crate::screens::{add_camera, GameStateEnum};
use crate::ui::toast::ToastCount;
use crate::ui::{buttons, fonts, live, theme};
use bevy::prelude::*;
use bevy::window::WindowResizeConstraints;
use shared::protocol::server_address;

#[tokio::main]
async fn main() {
    let (receiver, sender) = start_network(server_address());
    // Initialize Bevy app
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Monopoly".to_owned(),
            // Texts become too small to read below this.
            resize_constraints: WindowResizeConstraints {
                min_width: 960.0,
                min_height: 540.0,
                ..default()
            },
            ..default()
        }),
        ..default()
    }))
    .add_plugins(fonts::font_plugin)
    .add_plugins(display::display_plugin)
    .init_state::<GameStateEnum>()
    .insert_resource(GamesState::default())
    .insert_resource(receiver)
    .insert_resource(sender)
    .insert_resource(ToastCount(0))
    .insert_resource(ClearColor(theme::COLOR_BACKGROUND))
    .add_systems(Startup, add_camera)
    .add_systems(Update, buttons::button_color_system)
    .add_plugins(live::live_plugin)
    .add_plugins(screens::menu::menu_plugin)
    .add_plugins(screens::board::game_plugin);

    #[cfg(debug_assertions)]
    app.add_plugins(inspector::inspector_plugin);

    app.run();
}
