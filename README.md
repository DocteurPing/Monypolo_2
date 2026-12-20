# Monypolo_2
Monypolo_2 is a multiplayer board game implemented in Rust. The game features a client-server architecture, where the server applies the rules and manages the game state, and the client shows it and passes on what the player does.

## Features
- Multiplayer support
- Real-time communication between client and server
- Interactive user interface with various game screens
- Game state management
- Customizable game assets

## How to run 
```bash
git clone https://github.com/yourusername/Monypolo_2.git
cd Monypolo_2
cd client
cargo build
cd ../server
cargo build
```
To run the server 
```bash
cd server
cargo run
```
To run the client
```bash
cd client
cargo run
```

Or start a server and two clients at once with `./scripts/run-dev.sh`.

Both the server and the client use `127.0.0.1:8080`. Set `MONYPOLO_ADDRESS` to
use another address, for example to play over a network:
```bash
MONYPOLO_ADDRESS=0.0.0.0:8080 cargo run -p server
MONYPOLO_ADDRESS=192.168.1.20:8080 cargo run -p client
```

The messages they exchange are defined in `shared/src/protocol.rs`.
