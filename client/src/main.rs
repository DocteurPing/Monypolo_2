// Keeps Windows from opening a console window next to the game.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod communication;
mod descriptions;
mod display;
mod game_state;
mod helpers;
#[cfg(debug_assertions)]
mod inspector;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod playthrough_tests;
mod screens;
#[cfg(test)]
mod test_client;
mod tools;
mod trade_draft;
mod ui;
#[cfg(test)]
mod window_tests;

use crate::communication::start_network;
use bevy::prelude::*;
use shared::protocol::server_address;

#[tokio::main]
async fn main() {
    let (receiver, sender) = start_network(server_address());
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(app::window()));
    app::add_game(&mut app, receiver, sender);

    #[cfg(debug_assertions)]
    app.add_plugins(inspector::inspector_plugin);

    app.run();
}
