//! The server of the game. It is a library so that tests of the client can run
//! one; `main.rs` is the program.

mod client;
mod communication;
mod computer;
mod room;
mod rules;
mod server_state;
mod session;
#[cfg(test)]
mod test;

use crate::server_state::ServerState;
use std::sync::Arc;
use tokio::net::TcpListener;

/// Serves everyone who connects, forever.
pub async fn run(listener: TcpListener) {
    communication::serve(listener, Arc::new(ServerState::default())).await;
}
