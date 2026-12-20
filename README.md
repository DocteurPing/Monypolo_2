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
Enter a name. Then there are two ways to play:
- With anyone: choose how many players you want (2 to 6), and click "Join game".
  The game starts as soon as enough players have joined with the same choice.
- With friends: one of you clicks "Create private game" and tells the others the
  code. They type it in the menu and click "Join". Once 2 to 6 players are there,
  whoever is the host starts the game. If the host leaves before that, the player
  who joined next becomes the host.

| Key   | Action                                                  |
|-------|---------------------------------------------------------|
| Space | Roll the dice                                           |
| B     | Buy the tile you landed on, or bid the lowest amount    |
| N     | Auction the tile instead, pass, or decline a trade      |
| P     | Pay $50 to leave jail                                   |
| C     | Use a card to leave jail                                |
| T     | Trade, or cancel a trade                                |
| Enter | Offer the trade                                         |
| Y     | Accept a trade                                          |

Point at a tile to see its price, rent and owner. During your turn, click one of
your tiles to build, sell houses, mortgage it or pay the mortgage back. While you
put a trade together, click the tiles that should change hands.

The rules are the usual ones:
- A tile that its finder doesn't buy is auctioned. Everyone can bid.
- A full color doubles the rent, and allows you to build houses. They have to be
  spread evenly, and the fifth one is a hotel.
- If you can't pay, you have to mortgage tiles, sell houses or trade. You are
  bankrupt once that isn't enough.
- Some things are simpler: the bank never runs out of houses, mortgaged tiles
  change hands without a fee, and you can only build, mortgage and offer trades
  (up to 3) during your own turn.

## Development
The messages they exchange are defined in `shared/src/protocol.rs`.
