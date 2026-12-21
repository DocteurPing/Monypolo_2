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
mod saved;
mod screens;
#[cfg(test)]
mod test_client;
mod tools;
mod trade_draft;
mod ui;
#[cfg(test)]
mod window_tests;

use crate::communication::start_network;
use crate::saved::SaveFile;
use bevy::prelude::*;
use shared::protocol::address_from_environment;

#[tokio::main]
async fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(app::window()));

    // Only here, so that tests can't touch what the player has saved.
    let folder = dirs::config_dir().map(|folder| folder.join("Monypolo"));
    let file = SaveFile::open(folder.as_deref());
    let (state, receiver, sender) = start_network(file, address_from_environment());
    app::add_game(&mut app, state, receiver, sender);

    #[cfg(debug_assertions)]
    app.add_plugins(inspector::inspector_plugin);

    app.run();
}
