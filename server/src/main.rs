use shared::protocol::server_address;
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
    // With port 0, only the system knows which one it is.
    let address = listener
        .local_addr()
        .map_or(address, |address| address.to_string());
    println!("Server running on {address}");

    server::run(listener).await;
}
