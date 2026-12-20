mod client;
mod communication;
mod room;
mod rules;
mod server_state;
mod session;
#[cfg(test)]
mod test;

use crate::communication::serve;
use crate::server_state::ServerState;
use shared::protocol::server_address;
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    env_logger::init();
    let address = server_address();
    let listener = match TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("Cannot listen on {address}: {e}");
            std::process::exit(1);
        }
    };
    println!("Server running on {address}");

    serve(listener, Arc::new(ServerState::default())).await;
}
