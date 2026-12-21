# Monypolo_2
Monypolo_2 is a multiplayer board game implemented in Rust. The game features a client-server architecture, where the server applies the rules and manages the game state, and the client shows it and passes on what the player does.

## Features
- Multiplayer support
- Computer players, to play alone or to fill empty seats
- Real-time communication between client and server
- Interactive user interface with various game screens
- Game state management
- Customizable game assets

## How to run
### Download the game
Get the archive for your system from the
[latest release](https://github.com/DocteurPing/Monypolo_2/releases/latest) and
unpack it:

| System                             | Archive                      |
|------------------------------------|------------------------------|
| Windows                            | `windows-x86_64.zip`         |
| macOS with Apple silicon (M1, ...) | `macos-apple-silicon.tar.gz` |
| macOS with an Intel processor      | `macos-intel.tar.gz`         |
| Linux                              | `linux-x86_64.tar.gz`        |

It contains two programs: `client` is the game, and `server` is what the players
connect to. Only one of you has to run the server.

The programs are not signed, so macOS and Windows warn you about them the first
time. If you trust this repository, you can start them anyway:
- **Windows**: click "More info" in the blue window, then "Run anyway".
- **macOS**: close the warning, open System Settings > Privacy & Security, and
  click "Open Anyway" further down. This is needed once for each program. Or
  allow both at once by running this in the unpacked folder:
  ```bash
  xattr -d com.apple.quarantine client server
  ```

On Linux, the game needs ALSA, udev and a graphics driver that supports Vulkan.
Most desktop systems have them already.

### Play over a network
Both programs use `127.0.0.1:8080`, which only works on a single computer. Set
`MONYPOLO_ADDRESS` to use another address. Run these commands in the unpacked
folder.

Whoever runs the server has to accept connections from other computers:
```bash
# macOS and Linux
MONYPOLO_ADDRESS=0.0.0.0:8080 ./server
```
```powershell
# Windows (PowerShell)
$env:MONYPOLO_ADDRESS = "0.0.0.0:8080"; .\server.exe
```

Everyone then starts the game with the address of that computer, for example
`192.168.1.20`:
```bash
# macOS and Linux
MONYPOLO_ADDRESS=192.168.1.20:8080 ./client
```
```powershell
# Windows (PowerShell)
$env:MONYPOLO_ADDRESS = "192.168.1.20:8080"; .\client.exe
```

The firewall of the server's computer has to allow port 8080. To play over the
internet, its router has to forward that port too. Use the same release
everywhere: different versions may not understand each other.

### Build it yourself
With [Rust](https://rustup.rs) installed:
```bash
git clone https://github.com/DocteurPing/Monypolo_2.git
cd Monypolo_2
cargo run -p server
```
Then start the game in a second terminal:
```bash
cargo run -p client
```
Or start a server and two clients at once with `./scripts/run-dev.sh`. On Linux,
Bevy needs [a few packages](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md)
first.

These are development builds, in which Escape opens an inspector that shows
everything in the game. Add `--release` for the version that players get.

## How to play
Enter a name. Then there are two ways to play:
- With anyone: choose how many players you want (2 to 6), and click "Join game".
  The game starts as soon as enough players have joined with the same choice.
- With friends: one of you clicks "Create private game" and tells the others the
  code. They type it in the menu and click "Join". Once 2 to 6 players are there,
  whoever is the host starts the game. If the host leaves before that, the player
  who joined next becomes the host.

The host of a private game can also click "Add a computer" to put computer players
into empty seats, and "Remove" to take them out again. So two friends can play a
bigger game, and you can play alone: create a private game, add at least one
computer player, and start.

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

Computer players are marked with "computer" in the list of players. They follow the
same rules, and know nothing that you can't see:
- They wait a moment before everything they do, so that you can follow.
- They bid up to what a tile is worth to them, and pay their debts with mortgages
  before they sell houses.
- You can trade with them. They accept what is fair, and a tile that completes a
  color counts for more, on both sides. Now and then they offer you a trade, which
  you have 30 seconds to answer.
- The game ends when no person is left in it, because everyone is bankrupt or has
  left. The richest computer player wins then.
- They are always ready for a rematch, which starts once every person who is still
  there wants it.

## Development
The messages that client and server exchange are defined in
`shared/src/protocol.rs`. How the computer players decide is in
`server/src/computer.rs`: they get the same snapshot of the game as the clients,
and answer with the same messages.

Run the tests with:
```bash
cargo test --workspace
```
They need no window, and no server: where they play over the network, they start
their own. `RANDOM_GAMES=5000` in front of it plays that many games to test the
rules, instead of 100.

Another test needs a graphics driver. It draws every screen, checks that
everything can be seen, and saves the pictures in `target/pictures`:
```bash
cargo test -p client pictures -- --ignored
```

For every pull request, the tests run on Linux, Windows and macOS, and
`cargo fmt --all --check` and `cargo clippy` must have nothing to complain about.
The pictures are at the bottom of the run's page.
