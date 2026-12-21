//! Plays a whole game on a real server, and saves what one of the players sees
//! after everything they do, in `target/playthrough`. Nothing is checked: this
//! is for looking at the game the way players do:
//!
//! ```bash
//! cargo test -p client playthrough -- --ignored --nocapture
//! ```

use crate::network_tests::{game, players, settle, start_server, wait_until, Random};
use crate::test_client::Client;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use shared::estate;
use shared::protocol::{GameSnapshot, Phase, TradeItems};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Takes the pictures, and names them in order.
struct Camera {
    folder: PathBuf,
    count: usize,
    last: String,
}

impl Camera {
    fn new() -> Self {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/playthrough");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Camera {
            folder,
            count: 0,
            last: String::new(),
        }
    }

    fn shoot(&mut self, client: &mut Client, what: &str) {
        client.wait(0.6); // Lets the tokens and dice settle.
        let picture = client.take_picture();
        let picture = picture.try_into_dynamic().unwrap().to_rgb8();
        self.count += 1;
        let name = format!("{:03} {what}.png", self.count).replace('/', "-");
        picture.save(self.folder.join(&name)).unwrap();
        println!("{name}");
    }

    /// Only if something changed for this player since the last picture.
    fn shoot_changes(&mut self, client: &mut Client, what: &str) {
        let now = format!("{:?}", client.texts());
        if now != self.last {
            self.last = now;
            self.shoot(client, what);
        }
    }
}

fn value(game: &GameSnapshot, items: &TradeItems) -> u32 {
    let tiles = items
        .tiles
        .iter()
        .filter_map(|&tile| game.board[tile].price());
    items.money + tiles.sum::<u32>() + 50 * u32::from(items.jail_cards)
}

/// A tile of someone else, preferably one that would complete a set.
fn wanted_tile(game: &GameSnapshot, me: Uuid) -> Option<usize> {
    let theirs = |&tile: &usize| {
        let owner = game.board[tile].owner();
        owner.is_some_and(|owner| {
            owner != me && estate::check_tradable(&game.board, tile, owner).is_ok()
        })
    };
    let completes = |&tile: &usize| {
        let Some(group) = game.board[tile].group() else {
            return false;
        };
        let others: Vec<_> = estate::group_tiles(&game.board, group).collect();
        let mine = others.iter().filter(|t| t.owner() == Some(me)).count();
        mine + 1 == others.len()
    };
    let tiles: Vec<_> = (0..game.board.len()).filter(theirs).collect();
    (tiles.iter().copied().find(completes)).or(tiles.first().copied())
}

/// Does what a careful player would do now, and says what it was.
fn play_well(client: &mut Client, random: &mut Random, trades: &mut usize) -> Option<String> {
    let game = game(client)?;
    let me = client.state().id;
    let my = game.player(me)?.clone();
    let has = |client: &mut Client, button: &str| client.has_button(button);

    if has(client, "Accept (Y)") {
        let trade = game.trade.as_ref()?;
        let button = if value(&game, &trade.give) >= value(&game, &trade.take) {
            "Accept (Y)"
        } else {
            "Decline (N)"
        };
        client.click(button);
        return Some(button.to_owned());
    }
    if has(client, "Buy (B)") {
        client.click("Buy (B)");
        return Some("buy".to_owned());
    }
    if let Phase::Auction { bid, position, .. } = game.phase {
        let price = game.board[position].price().unwrap_or(0);
        if has(client, "Bid +10") && bid + 10 <= price && my.money > bid + 300 {
            client.click("Bid +10");
            return Some("bid".to_owned());
        }
        if has(client, "Pass (N)") {
            client.click("Pass (N)");
            return Some("pass".to_owned());
        }
        return None;
    }
    if game.current_player != me {
        return None;
    }
    if let Phase::AwaitingPayment { .. } = game.phase {
        let all = 0..game.board.len();
        let sell = all
            .clone()
            .find(|&t| estate::house_value(&game.board, t, me).is_ok());
        let mortgage = all
            .clone()
            .find(|&t| estate::mortgage_value(&game.board, t, me).is_ok());
        for (tile, button) in [(sell, "Sell"), (mortgage, "Mortgage")] {
            if let Some(tile) = tile {
                client.click_tile(tile);
                client.click(button);
                return Some(format!("{button} to pay"));
            }
        }
        return None;
    }
    if has(client, "Roll (Space)") {
        // Before rolling: build, or try to complete a set.
        let can_build = |t: &usize| {
            let cost = estate::build_cost(&game.board, *t, me);
            cost.is_ok_and(|cost| my.money > cost + 250)
        };
        if let Some(tile) = (0..game.board.len()).find(can_build) {
            client.click_tile(tile);
            client.click("Build");
            return Some("build".to_owned());
        }
        let can_trade = has(client, "Trade (T)") && *trades < 6;
        if let Some(tile) = wanted_tile(&game, me).filter(|_| can_trade && random.below(4) == 0) {
            *trades += 1;
            client.click("Trade (T)");
            client.click_tile(tile);
            for _ in 0..1 + random.below(3) {
                client.click("Give +100");
            }
            return Some("trade".to_owned());
        }
        if has(client, "Pay $50 (P)") && my.money > 400 {
            client.click("Pay $50 (P)");
            return Some("pay the fine".to_owned());
        }
        if has(client, "Use card (C)") {
            client.click("Use card (C)");
            return Some("use the card".to_owned());
        }
        client.click("Roll (Space)");
        return Some("roll".to_owned());
    }
    if has(client, "Offer (Enter)") {
        client.click("Offer (Enter)");
        return Some("offer".to_owned());
    }
    if has(client, "Cancel (T)") {
        client.click("Cancel (T)");
        return Some("cancel the trade".to_owned());
    }
    None
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a graphics driver, and takes long"]
async fn playthrough() {
    let address = start_server().await;
    let mut camera = Camera::new();
    let mut me = Client::with_pictures_connected_to(address.to_string());
    wait_until(std::slice::from_mut(&mut me), "the menu", |c| {
        !c[0].state().is_offline
    });
    camera.shoot(&mut me, "start");
    for letter in "Ann".chars() {
        me.press(KeyCode::KeyA, Key::Character(letter.to_string().into()));
    }
    camera.shoot(&mut me, "a name is typed");
    me.press(KeyCode::Enter, Key::Enter);
    wait_until(std::slice::from_mut(&mut me), "welcome", |c| {
        c[0].has_button("Join game")
    });
    camera.shoot(&mut me, "welcome");
    me.click("3");
    me.click("Join game");
    camera.shoot(&mut me, "waiting");

    let mut clients = vec![me];
    clients.extend(players(address, 2));
    for other in &mut clients[1..] {
        other.click("3");
        other.click("Join game");
    }
    wait_until(&mut clients, "the game starts", |clients| {
        clients.iter().all(|client| client.state().game.is_some())
    });
    settle(&mut clients);
    camera.shoot(&mut clients[0], "the game starts");

    let mut random = Random(7);
    let mut trades = 0;
    for step in 0..3000 {
        if camera.count >= 200 || game(&clients[0]).is_none() {
            break;
        }
        if let Some(done) = play_well(&mut clients[0], &mut random, &mut trades) {
            settle(&mut clients);
            camera.shoot(&mut clients[0], &done);
            continue;
        }
        let other = 1 + random.below(2);
        if let Some(clicked) = crate::network_tests::do_something(&mut clients[other], &mut random)
        {
            settle(&mut clients);
            let what = format!("others - {clicked} ({step})");
            camera.shoot_changes(&mut clients[0], &what);
        }
        if clients[0].shows("You win!") || clients[0].has_button("Rematch") {
            camera.shoot(&mut clients[0], "the end");
            break;
        }
    }
}
