//! Games of several complete clients on a real server.

#[cfg(debug_assertions)]
use crate::communication::MessageSender;
use crate::descriptions::describe_rejection;
use crate::descriptions::tests::REJECTIONS;
use crate::saved::tests::{saved, TestFolder};
use crate::saved::{SaveFile, Saved};
use crate::test_client::Client;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use shared::estate;
#[cfg(debug_assertions)]
use shared::protocol::ClientMessage;
use shared::protocol::{GameSnapshot, Phase, Rejection};
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(20);
const MOST_GAMES: usize = 20;

pub(crate) async fn start_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(server::run(listener));
    address
}

/// Keeps all clients running until the condition holds.
pub(crate) fn wait_until(
    clients: &mut [Client],
    what: &str,
    is_done: impl Fn(&mut [Client]) -> bool,
) {
    let start = Instant::now();
    while !is_done(clients) {
        assert!(start.elapsed() < PATIENCE, "waited too long until {what}");
        for client in clients.iter_mut() {
            client.app.update();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The game as a client sees it, without the clock, which is never the same.
pub(crate) fn game(client: &Client) -> Option<GameSnapshot> {
    let mut game = client.state().game.clone()?;
    game.time_left_ms = 0;
    Some(game)
}

/// Waits until every client has the answer to what it did, and all agree.
pub(crate) fn settle(clients: &mut [Client]) {
    wait_until(clients, "all clients agree", |clients| {
        let first = game(&clients[0]);
        let mut clients = clients.iter();
        clients.all(|client| !client.state().is_waiting && game(client) == first)
    });
}

/// Clients in the menu, with names.
pub(crate) fn players(address: SocketAddr, count: usize) -> Vec<Client> {
    let files = (0..count).map(|_| SaveFile::open(None));
    players_with(address, files.collect())
}

/// Like [`players`], but each of them has a file to remember things in.
fn players_with(address: SocketAddr, files: Vec<SaveFile>) -> Vec<Client> {
    let mut clients: Vec<_> = files
        .into_iter()
        .map(|file| Client::remembering(file, Some(address.to_string())))
        .collect();
    for (seat, client) in clients.iter_mut().enumerate() {
        let digit = Key::Character(seat.to_string().into());
        client.press(KeyCode::KeyA, Key::Character("É".into()));
        client.press(KeyCode::Digit0, digit);
        client.press(KeyCode::Enter, Key::Enter);
    }
    wait_until(&mut clients, "everyone is welcome", |clients| {
        clients.iter_mut().all(|c| c.has_button("Join game"))
    });
    clients
}

/// Clients in the same game.
pub(crate) fn start_game(address: SocketAddr, count: usize) -> Vec<Client> {
    start_game_of(players(address, count))
}

/// Lets clients in the menu play with each other.
fn start_game_of(mut clients: Vec<Client>) -> Vec<Client> {
    let count = clients.len();
    for client in &mut clients {
        client.click(&count.to_string());
        client.click("Join game");
    }
    wait_until(&mut clients, "the game starts", |clients| {
        clients.iter().all(|client| client.state().game.is_some())
    });
    settle(&mut clients);
    clients
}

/// Numbers that look random, but are always the same for the same seed.
pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    pub(crate) fn one_of<T: Clone>(&mut self, choices: &[T]) -> Option<T> {
        let index = self.below(choices.len().max(1));
        choices.get(index).cloned()
    }
}

/// Clicks something that is possible, as a player without a plan would do.
pub(crate) fn do_something(client: &mut Client, random: &mut Random) -> Option<String> {
    let board = game(client)?.board;
    let id = client.state().id;
    let is_trading = client.state().trade_draft.is_some();
    if is_trading || random.below(4) == 0 {
        let all = 0..board.len();
        let to_build = |&tile: &usize| estate::build_cost(&board, tile, id).is_ok();
        let mut tiles: Vec<_> = all.clone().filter(to_build).collect();
        if tiles.is_empty() || is_trading {
            // The client explains itself why others can't be traded, in the
            // same words as the server.
            let is_tradable = |&tile: &usize| {
                let owner = board[tile].owner();
                owner.is_some_and(|owner| estate::check_tradable(&board, tile, owner).is_ok())
            };
            tiles = all.filter(is_tradable).collect();
        }
        if let Some(tile) = random.one_of(&tiles) {
            client.click_tile(tile);
        }
    }
    let mut buttons = client.buttons();
    // The first two end the game, which is another test.
    buttons.retain(|button| !["Leave", "Menu", "Mute"].contains(&button.as_str()));
    let is_useful = |button: &&String| ["Build", "Offer (Enter)"].contains(&button.as_str());
    let useful = buttons.iter().find(is_useful).cloned();
    let button = useful
        .filter(|_| random.below(2) == 0)
        .or_else(|| random.one_of(&buttons))?;
    client.click(&button);
    Some(button)
}

/// Lets clients click at random, and checks that they always agree, and that the
/// server never refuses what they were offered. Returns what was clicked.
fn play(clients: &mut [Client], random: &mut Random, steps: usize) -> BTreeSet<String> {
    let mut refusals = REJECTIONS.to_vec();
    // Only the server knows whether someone who owes money can trade this.
    refusals.retain(|reason| *reason != Rejection::TradeLeavesDebt);
    let refusals: Vec<_> = refusals.into_iter().map(describe_rejection).collect();
    let mut clicked = BTreeSet::new();
    for _ in 0..steps {
        let player = random.below(clients.len());
        let before = clients[player].state().center();
        let Some(button) = do_something(&mut clients[player], random) else {
            continue;
        };
        settle(clients);
        let texts = clients[player].texts();
        let refusal = texts.iter().find(|text| refusals.contains(text));
        assert_eq!(refusal, None, "after {button:?} in {before:?}");
        clicked.insert(button);
    }
    clicked
}

#[tokio::test(flavor = "multi_thread")]
async fn random_games_are_the_same_for_everyone() {
    let address = start_server().await;
    let mut missing = BTreeSet::from([
        "Roll (Space)",
        "Buy (B)",
        "Auction (N)",
        "Bid +10",
        "Pass (N)",
        "Offer (Enter)",
        "Accept (Y)",
        "Decline (N)",
        "Withdraw (T)",
        "Mortgage",
        "Pay back",
    ]);
    // The dice of the server are really random, so how long it takes until
    // everything has happened is never the same.
    for game in 0..MOST_GAMES {
        let mut clients = start_game(address, [2, 3, 6][game % 3]);
        let mut random = Random(game as u64 + 1);
        for button in play(&mut clients, &mut random, 600) {
            missing.remove(button.as_str());
        }
        if game >= 2 && missing.is_empty() {
            return;
        }
    }
    panic!("nobody ever clicked {missing:?}");
}

/// Owning all tiles of a color takes too much luck for the random games.
#[cfg(debug_assertions)] // The shortcut only exists there.
#[tokio::test(flavor = "multi_thread")]
async fn everyone_sees_what_is_built() {
    let address = start_server().await;
    let mut clients = start_game(address, 2);
    let current = game(&clients[0]).unwrap().current_player;
    clients.sort_by_key(|client| client.state().id != current);
    let sender = clients[0].app.world().resource::<MessageSender>();
    sender.send(ClientMessage::DebugTakeAllProperties);
    let position = 39;
    wait_until(&mut clients, "the player has everything", |clients| {
        let owner = |client| game(client).unwrap().board[position].owner();
        clients.iter().all(|client| owner(client) == Some(current))
    });
    clients[0].click_tile(position);
    let houses = |client: &Client| game(client).unwrap().board[position].houses();
    for (button, left) in [("Build", 1), ("Sell", 0)] {
        clients[0].click(button);
        settle(&mut clients);
        assert_eq!(houses(&clients[1]), left, "{button}");
    }
    clients[0].click("Mortgage");
    settle(&mut clients);
    assert!(game(&clients[1]).unwrap().board[position].is_mortgaged());
    clients[0].click("Pay back");
    settle(&mut clients);
    assert!(!game(&clients[1]).unwrap().board[position].is_mortgaged());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_ends_and_is_played_again() {
    let address = start_server().await;
    let mut clients = start_game(address, 3);
    // Leaving has to be confirmed.
    clients[0].click("Leave");
    clients[0].click("Leave");
    wait_until(&mut clients, "the first one is in the menu", |clients| {
        clients[0].has_button("Join game")
    });
    let [_, others @ ..] = &mut clients[..] else {
        unreachable!()
    };
    wait_until(others, "the others know that they left", |clients| {
        let players = |client| game(client).unwrap().players;
        let left = |client| players(client).iter().filter(|p| !p.is_out).count();
        clients.iter().all(|client| left(client) == 2)
    });
    settle(others);
    others[0].click("Leave");
    others[0].click("Leave");
    wait_until(others, "the game is over", |clients| {
        clients[1].shows("You win!") && clients[0].has_button("Join game")
    });

    // Everyone is free again.
    for client in &mut clients {
        if client.has_button("Menu") {
            client.click("Menu");
        }
    }
    wait_until(&mut clients, "all are in the menu", |clients| {
        clients.iter_mut().all(|c| c.has_button("Join game"))
    });
    for client in &mut clients {
        client.click("3");
        client.click("Join game");
    }
    wait_until(&mut clients, "another game starts", |clients| {
        clients.iter().all(|client| client.state().game.is_some())
    });
    settle(&mut clients);
    assert!(game(&clients[0]).unwrap().phase == Phase::AwaitingRoll);
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_meet_in_a_private_game() {
    let address = start_server().await;
    let mut clients = players(address, 3);
    clients[0].click("Create private game");
    let code = |client: &Client| Some(client.state().room.as_ref()?.code.clone());
    wait_until(&mut clients, "there is a code", |clients| {
        code(&clients[0]).is_some()
    });
    let code = code(&clients[0]).unwrap();
    for client in &mut clients[1..] {
        for letter in code.to_lowercase().chars() {
            let key = Key::Character(letter.to_string().into());
            client.press(KeyCode::KeyA, key);
        }
        client.click("Join");
    }
    wait_until(&mut clients, "everyone is there", |clients| {
        clients.iter_mut().all(|c| c.shows("Players (3 of 6)"))
    });
    assert!(!clients[1].has_button("Start game"));
    clients[0].click("Start game");
    wait_until(&mut clients, "the game starts", |clients| {
        clients.iter().all(|client| client.state().game.is_some())
    });
    settle(&mut clients);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_person_can_play_against_the_computer() {
    let address = start_server().await;
    let mut clients = players(address, 1);
    clients[0].click("Create private game");
    for count in 1..=3 {
        let shown = format!("Players ({count} of 6)");
        wait_until(&mut clients, &shown, |clients| clients[0].shows(&shown));
        clients[0].click("Add a computer");
    }
    wait_until(&mut clients, "three are there", |clients| {
        clients[0].has_button("Remove 3")
    });
    clients[0].click("Remove 2");
    wait_until(&mut clients, "one of them is gone", |clients| {
        clients[0].shows("Players (3 of 6)")
    });
    clients[0].click("Start game");
    wait_until(&mut clients, "the game starts", |clients| {
        game(&clients[0]).is_some()
    });

    // One round, in which everybody rolls.
    let players = game(&clients[0]).unwrap().players;
    let mut waiting: BTreeSet<_> = players.iter().map(|player| player.id).collect();
    let mut random = Random(3);
    let start = Instant::now();
    while !waiting.is_empty() {
        assert!(start.elapsed() < 3 * PATIENCE, "{waiting:?} never rolled");
        let before = clients[0].state().rolls;
        do_something(&mut clients[0], &mut random);
        clients[0].app.update();
        if clients[0].state().rolls != before {
            waiting.remove(&clients[0].state().last_roller.unwrap());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Passes everything on to the server, until the cable is pulled.
struct Cable {
    address: SocketAddr,
    connections: Arc<Mutex<JoinSet<()>>>,
}

impl Cable {
    async fn to(server: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let connections = Arc::new(Mutex::new(JoinSet::new()));
        let open = Arc::clone(&connections);
        tokio::spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                open.lock().unwrap().spawn(async move {
                    let mut server = TcpStream::connect(server).await.unwrap();
                    let _ = copy_bidirectional(&mut client, &mut server).await;
                });
            }
        });
        Cable {
            address,
            connections,
        }
    }

    /// Ends all connections. New ones are possible right away.
    fn pull(&self) {
        self.connections.lock().unwrap().abort_all();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_connection_comes_back_in_the_middle_of_a_game() {
    let address = start_server().await;
    let cable = Cable::to(address).await;
    let mut clients = players(address, 1);
    clients.extend(players(cable.address, 1));
    for client in &mut clients {
        client.click("2");
        client.click("Join game");
    }
    wait_until(&mut clients, "the game starts", |clients| {
        clients.iter().all(|client| client.state().game.is_some())
    });
    settle(&mut clients);
    let mut random = Random(4);
    for _ in 0..3 {
        play(&mut clients, &mut random, 50);
        let id = clients[1].state().id;
        cable.pull();
        wait_until(&mut clients, "both notice", |clients| {
            let game = game(&clients[0]).unwrap();
            let is_connected = game.player(id).unwrap().is_connected;
            clients[1].state().is_offline && !is_connected
        });
        assert!(!clients[1].has_button("Roll (Space)"));
        wait_until(&mut clients, "the connection is back", |clients| {
            let game = game(&clients[0]).unwrap();
            let is_connected = game.player(id).unwrap().is_connected;
            !clients[1].state().is_offline && is_connected
        });
        settle(&mut clients);
        assert_eq!(clients[1].state().id, id, "it is still the same player");
    }
}

/// Opens the file that this address was saved in, once it is free. The network
/// of a client that was closed takes a moment to end.
fn reopen(folder: &TestFolder, address: SocketAddr) -> SaveFile {
    let start = Instant::now();
    loop {
        let file = folder.open();
        if file.saved().address == address.to_string() {
            return file;
        }
        assert!(start.elapsed() < PATIENCE, "the file never got free");
        drop(file); // That was another one.
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn players_get_back_into_their_game_after_a_restart() {
    let address = start_server().await;
    // Both play on the same computer, so they share the folder.
    let folder = TestFolder::new();
    let files = vec![folder.open(), folder.open()];
    let mut clients = start_game_of(players_with(address, files));
    play(&mut clients, &mut Random(3), 30);
    let ids = [0, 1].map(|index| clients[index].state().id);
    let names = [0, 1].map(|index| clients[index].state().local_name.clone());

    for closed in [1, 0, 1] {
        let id = ids[closed];
        clients.remove(closed);
        wait_until(&mut clients, "the other one notices", |clients| {
            let game = game(&clients[0]).unwrap();
            !game.player(id).unwrap().is_connected
        });
        let file = reopen(&folder, address);
        clients.insert(closed, Client::remembering(file, None));
        wait_until(&mut clients, "the game is back", |clients| {
            clients[closed].state().game.is_some()
        });
        settle(&mut clients);
        for index in [0, 1] {
            let state = clients[index].state();
            assert_eq!(state.id, ids[index], "they are still the same");
            assert_eq!(state.local_name, names[index]);
            let game = game(&clients[index]).unwrap();
            assert!(game.players.iter().all(|player| player.is_connected));
        }
        // They can really play again.
        play(&mut clients, &mut Random(closed as u64 + 5), 30);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_that_is_gone_after_a_restart_leads_to_the_menu() {
    let address = start_server().await;
    let folder = TestFolder::new();
    let mut file = folder.open();
    let token = Some(Uuid::new_v4()); // The server has never heard of it.
    file.update(|s| *s = saved(&address.to_string(), "Ann", token));
    let mut clients = vec![Client::remembering(file, None)];
    wait_until(&mut clients, "the player is welcome", |clients| {
        clients[0].has_button("Join game")
    });
    assert!(clients[0].shows("Playing as Ann"));
    assert!(clients[0].state().game.is_none());

    // The next time, there is nothing to get back to.
    clients.clear();
    let file = reopen(&folder, address);
    let expected: Saved = saved(&address.to_string(), "Ann", None);
    assert_eq!(*file.saved(), expected);
    let mut client = Client::remembering(file, None);
    assert!(client.has_button("Connect"));
    client.press(KeyCode::Enter, Key::Enter);
    let clients = std::slice::from_mut(&mut client);
    wait_until(clients, "the player is welcome again", |clients| {
        clients[0].shows("Playing as Ann")
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_player_moves_to_the_server_of_a_friend() {
    let friend = start_server().await;
    // Nothing listens where the player starts.
    let nothing = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = nothing.local_addr().unwrap().to_string();
    drop(nothing);
    let mut client = Client::connected_to(address.clone());
    client.press(KeyCode::KeyA, Key::Character("A".into()));
    client.press(KeyCode::Enter, Key::Enter);
    let mut clients = vec![client];
    wait_until(&mut clients, "the player knows that", |clients| {
        clients[0].shows("No server answers at this address")
    });

    clients[0].press(KeyCode::Tab, Key::Tab);
    for _ in address.chars() {
        clients[0].press(KeyCode::Backspace, Key::Backspace);
    }
    for letter in friend.to_string().chars() {
        let key = Key::Character(letter.to_string().into());
        clients[0].press(KeyCode::KeyA, key);
    }
    clients[0].press(KeyCode::Enter, Key::Enter);
    wait_until(&mut clients, "the player is on the server", |clients| {
        clients[0].shows(&format!("on {friend}"))
    });
    clients.extend(players(friend, 1));
    start_game_of(clients);
}
