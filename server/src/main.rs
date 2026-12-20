mod communication;
mod rules;
mod server_state;
#[cfg(test)]
mod test;
mod wire;

use crate::communication::serve;
use crate::server_state::ServerState;
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    env_logger::init();
    let state = Arc::new(ServerState::default());
    let listener = TcpListener::bind("127.0.0.1:8080").await.unwrap();

    println!("Server running on 127.0.0.1:8080");
    log::debug!("Server started!");

    serve(listener, state).await;
}
