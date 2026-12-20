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

## How to play
Enter a name, choose how many players you want (2 to 6), and join. The game
starts as soon as enough players have joined with the same choice.

| Key   | Action                          |
|-------|---------------------------------|
| Space | Roll the dice                   |
| B     | Buy the property you landed on  |
| N     | Don't buy it                    |

Point at a tile to see its price, rent and owner.

## Development
The messages they exchange are defined in `shared/src/protocol.rs`.
