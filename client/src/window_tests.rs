//! Tests of the complete game with a window: whether everything fits on every
//! screen, and what the mouse does.

use crate::communication::{Login, NetworkEvent};
use crate::screens::board::tile_at;
use crate::test_client::{is_shown, Client};
use crate::ui::event_log::LogLine;
use bevy::input::keyboard::Key;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use shared::board::HOTEL;
use shared::protocol::{
    CardDeck, ClientMessage, GameEvent, GameSnapshot, Phase, PlayerSnapshot, Rejection, RoomPlayer,
    RoomSnapshot, ServerMessage, Trade, TradeItems, MAX_NAME_LENGTH, PLAYERS_PER_GAME,
};
use uuid::Uuid;

/// The smallest window, the one the interface is designed for, and others that
/// are larger, wider and less wide.
const WINDOWS: [(u32, u32); 5] = [
    (960, 540),
    (1280, 720),
    (1920, 1080),
    (2560, 1080),
    (1024, 1024),
];

/// Something in the interface that has to be readable.
pub(crate) struct Item {
    entity: Entity,
    pub(crate) label: String,
    /// Whether some of it is missing that should be there. Long names may be cut.
    is_cut_off: bool,
    /// Where it is in the window, without what is cut off on purpose.
    pub(crate) area: Rect,
}

fn area(world: &World, node: Entity) -> Option<Rect> {
    let center = world.get::<UiGlobalTransform>(node)?.translation;
    let size = world.get::<ComputedNode>(node)?.size;
    Some(Rect::from_center_size(center, size))
}

fn ancestors(world: &World, entity: Entity) -> Vec<Entity> {
    let parent = |entity| world.get::<ChildOf>(entity).map(ChildOf::parent);
    std::iter::successors(parent(entity), |&entity| parent(entity)).collect()
}

/// Whether something is drawn there, so that what is inside shouldn't stick out.
fn is_box(world: &World, node: Entity) -> bool {
    let background = world.get::<BackgroundColor>(node);
    background.is_some_and(|color| color.0.alpha() > 0.0)
}

pub(crate) fn items(client: &mut Client) -> Vec<Item> {
    let world = client.app.world_mut();
    let mut nodes = world.query::<(Entity, Option<&Text>, Option<&Button>, Option<&Name>)>();
    let nodes: Vec<_> = nodes
        .iter(world)
        .filter_map(|(entity, text, button, name)| {
            let is_button = button.is_some();
            let label = match text {
                Some(text) => text.0.clone(),
                None if is_button => format!("[{}]", name?),
                None => return None,
            };
            (!label.trim().is_empty()).then_some((entity, label))
        })
        .collect();
    let items = nodes.into_iter().filter(|item| is_shown(world, item.0));
    items
        .filter_map(|(entity, label)| {
            let whole = area(world, entity)?;
            let mut area = whole;
            for ancestor in ancestors(world, entity) {
                let is_clipped = |node: &Node| !node.overflow.is_visible();
                if world.get::<Node>(ancestor).is_some_and(is_clipped) {
                    area = area.intersect(self::area(world, ancestor)?);
                }
            }
            Some(Item {
                entity,
                is_cut_off: world.get::<LogLine>(entity).is_some() && area != whole,
                label,
                area,
            })
        })
        .collect()
}

fn contains(outer: Rect, inner: Rect) -> bool {
    let outer = outer.inflate(1.0); // Sizes are rounded to whole pixels.
    outer.contains(inner.min) && outer.contains(inner.max)
}

/// Everything that can't be read, or is in the way of something else.
fn layout_problems(client: &mut Client) -> Vec<String> {
    let items = items(client);
    let has_board = client.state().game.is_some();
    let world = client.app.world_mut();
    let window = world.query::<&Window>().single(world).unwrap();
    let window = Rect::from_corners(Vec2::ZERO, window.size());
    let (camera, view) = world
        .query::<(&Camera, &GlobalTransform)>()
        .single(world)
        .unwrap();
    let tile_under = |point| tile_at(camera.viewport_to_world_2d(view, point).unwrap());

    let mut problems = vec![];
    for (index, item) in items.iter().enumerate() {
        let Item { label, area, .. } = item;
        if area.is_empty() {
            problems.push(format!("{label:?} has no room at all"));
            continue;
        }
        if item.is_cut_off {
            problems.push(format!("{label:?} is cut off"));
        }
        if !contains(window, *area) {
            problems.push(format!("{label:?} is outside of the window"));
        }
        let around = ancestors(world, item.entity);
        for outer in around.iter().filter(|outer| is_box(world, **outer)) {
            if !contains(self::area(world, *outer).unwrap(), *area) {
                problems.push(format!("{label:?} sticks out of its box"));
            }
        }
        let corners = [
            area.min,
            area.max,
            Vec2::new(area.min.x, area.max.y),
            Vec2::new(area.max.x, area.min.y),
            area.center(),
        ];
        if has_board
            && corners
                .into_iter()
                .any(|corner| tile_under(corner).is_some())
        {
            problems.push(format!("{label:?} covers a tile"));
        }
        for other in &items[index + 1..] {
            let overlap = area.intersect(other.area).inflate(-1.0);
            let is_nested = around.contains(&other.entity)
                || ancestors(world, other.entity).contains(&item.entity);
            if !overlap.is_empty() && !is_nested {
                problems.push(format!("{label:?} and {:?} overlap", other.label));
            }
        }
    }
    problems
}

/// A game that needs as much room as possible: six players with the longest
/// names, a lot of money and every state a player can be in.
fn full_game(client: &Client) -> GameSnapshot {
    let mut game = client.snapshot();
    let ids = [client.me, client.other].into_iter();
    let ids = ids.chain(std::iter::repeat_with(Uuid::new_v4));
    game.players = ids
        .take(*PLAYERS_PER_GAME.end())
        .enumerate()
        .map(|(seat, id)| PlayerSnapshot {
            id,
            name: long_name(seat),
            is_computer: seat == 2 || seat == 5,
            money: 20_000,
            position: seat * 7,
            jail_turns: if seat == 2 { 2 } else { 0 },
            jail_cards: 2,
            is_out: seat == 3,
            is_connected: seat != 4,
        })
        .collect();
    let owners: Vec<_> = game.players.iter().map(|player| player.id).collect();
    for (position, tile) in game.board.iter_mut().enumerate() {
        tile.set_owner(Some(owners[position % 2]));
    }
    for position in [37, 39] {
        game.board[position].set_owner(Some(client.me));
        game.board[position].set_houses(HOTEL);
    }
    game
}

fn long_name(seat: usize) -> String {
    format!("{seat}{}", "W".repeat(MAX_NAME_LENGTH - 1))
}

fn lot_of_items(tiles: impl Iterator<Item = usize>, client: &Client) -> TradeItems {
    let game = full_game(client);
    let tiles = tiles.filter(|&tile| game.board[tile].deed().is_some());
    TradeItems {
        money: 12_340,
        tiles: tiles.filter(|tile| ![37, 39].contains(tile)).collect(),
        jail_cards: 1,
    }
}

fn join(client: &mut Client, change: impl FnOnce(&mut GameSnapshot)) {
    let mut state = full_game(client);
    change(&mut state);
    client.receive(ServerMessage::GameJoined { state });
}

fn big_trade(client: &Client, is_mine: bool) -> Trade {
    let (me, other) = (client.me, client.other);
    let mine = lot_of_items((0..40).step_by(2), client);
    let theirs = lot_of_items((1..40).step_by(2), client);
    let (from, to, give, take) = if is_mine {
        (me, other, mine, theirs)
    } else {
        (other, me, theirs, mine)
    };
    Trade {
        id: 1,
        from,
        to,
        give,
        take,
    }
}

/// Types a long name and a long address, and tries to go there.
fn log_in_far_away(client: &mut Client) {
    client.click("Change");
    for text in [long_name(0), "WWW.".repeat(20) + "WWW:12345"] {
        for letter in text.chars() {
            client.press(KeyCode::KeyA, Key::Character(letter.to_string().into()));
        }
        client.press(KeyCode::Tab, Key::Tab);
    }
    client.click("Connect");
}

pub(crate) type Scene = (&'static str, fn(&mut Client));

/// Every screen with the most that it can show. They all start in the menu.
pub(crate) const SCENES: [Scene; 29] = [
    ("choosing a server", |client| client.click("Change")),
    ("a server that doesn't answer", |client| {
        log_in_far_away(client);
        client.network(NetworkEvent::Disconnected);
    }),
    ("a server with another version", |client| {
        log_in_far_away(client);
        client.network(NetworkEvent::Refused(Rejection::IncompatibleVersion));
    }),
    ("a server with a long name", |client| {
        log_in_far_away(client);
        client.network(NetworkEvent::Connected);
        client.welcome(Uuid::new_v4());
    }),
    ("choosing a game", |_| {}),
    ("a code that doesn't work", |client| {
        client.click("Mute");
        client.click("Join"); // Without a code.
        let reason = Rejection::RoomFull;
        client.receive(ServerMessage::Rejected { reason });
    }),
    ("no connection", |client| {
        client.network(NetworkEvent::Disconnected);
    }),
    ("waiting in the queue", |client| {
        client.click("Join game");
        let (waiting, players) = (5, 6);
        client.receive(ServerMessage::QueueStatus { waiting, players });
    }),
    ("a full private game", |client| {
        let ids = std::iter::once(client.me).chain(std::iter::repeat_with(Uuid::new_v4));
        let players = ids.take(6).enumerate();
        let players = players.map(|(seat, id)| RoomPlayer {
            id,
            name: long_name(seat),
            is_computer: seat > 3,
        });
        let room = RoomSnapshot {
            code: "WWWWW".to_owned(),
            players: players.collect(),
        };
        client.receive(ServerMessage::RoomStatus { room });
    }),
    ("a private game with the computer", |client| {
        let player = |id, name: &str, is_computer| RoomPlayer {
            id,
            name: name.to_owned(),
            is_computer,
        };
        let mut players = vec![player(client.me, "Me", false)];
        for name in ["Bolt", "Chip", "Dot"] {
            players.push(player(Uuid::new_v4(), name, true));
        }
        let code = "K7QMX".to_owned();
        let room = RoomSnapshot { code, players };
        client.receive(ServerMessage::RoomStatus { room });
    }),
    ("rolling", |client| join(client, |_| {})),
    ("against the computer", |client| {
        join(client, |game| {
            let names = ["Me", "Bolt", "Chip", "Dot", "Gizmo", "Sprocket"];
            for (seat, (player, name)) in game.players.iter_mut().zip(names).enumerate() {
                player.name = name.to_owned();
                player.is_computer = seat > 0;
                player.is_connected = true;
                player.money = 1500 - 130 * seat as u32;
            }
            game.current_player = game.players[1].id;
        });
    }),
    ("after a roll", |client| {
        join(client, |_| {});
        let state = client.state().game.clone().unwrap();
        let player = client.me;
        let dice = (6, 6);
        let events = vec![GameEvent::DiceRolled { player, dice }];
        client.receive(ServerMessage::GameUpdated { events, state });
    }),
    ("in jail", |client| {
        join(client, |game| game.players[0].jail_turns = 3);
    }),
    ("buying", |client| {
        join(client, |game| {
            game.phase = Phase::AwaitingBuyDecision;
            game.players[0].position = 34;
            game.board[34].set_owner(None);
        });
    }),
    ("a debt", |client| {
        let creditor = Some(client.other);
        join(client, |game| {
            let amount = 22_000;
            game.phase = Phase::AwaitingPayment { amount, creditor };
        });
    }),
    ("bidding", |client| {
        let bidder = Some(client.other);
        join(client, |game| {
            game.phase = Phase::Auction {
                position: 34,
                bid: 12_340,
                bidder,
                passed: vec![],
            }
        });
    }),
    ("after passing an auction", |client| {
        let (bidder, passed) = (Some(client.other), vec![client.me]);
        join(client, |game| {
            game.phase = Phase::Auction {
                position: 34,
                bid: 12_340,
                bidder,
                passed,
            }
        });
    }),
    ("putting a trade together", |client| {
        join(client, |_| {});
        client.click("Trade (T)");
        let trade = big_trade(client, true);
        for tile in trade.give.tiles.into_iter().chain(trade.take.tiles) {
            client.click_tile(tile);
        }
        for button in ["Give +100", "Take +100", "Give +10"] {
            client.click(button);
        }
        let side = crate::trade_draft::Side::Give;
        let button =
            crate::ui::trade_panel::line_button(client.state(), side, "Add your jail card");
        client.click(&button);
    }),
    ("a small trade", |client| {
        join(client, |game| {
            game.board[8].deed_mut().unwrap().is_mortgaged = true
        });
        client.click("Trade (T)");
        for tile in [6, 8, 1] {
            client.click_tile(tile);
        }
        client.click("Take +100");
    }),
    ("a trade that was offered", |client| {
        let trade = big_trade(client, false);
        join(client, |game| {
            game.current_player = trade.from;
            game.trade = Some(trade);
        });
    }),
    ("waiting for an answer to a trade", |client| {
        let trade = big_trade(client, true);
        join(client, |game| game.trade = Some(trade));
    }),
    ("the turn of someone who is gone", |client| {
        join(client, |game| game.current_player = game.players[4].id);
    }),
    ("a property with a hotel", |client| {
        join(client, |_| {});
        client.click_tile(39);
    }),
    ("a card and a long history", |client| {
        join(client, |_| {});
        let (player, deck) = (client.me, CardDeck::CommunityChest);
        // The longest one there is.
        let text = "The street is being repaved. Pay $40 per house and $115 per hotel.".to_owned();
        let trade = big_trade(client, true);
        let mut events = vec![GameEvent::TradeDone { trade }; 3];
        events.push(GameEvent::CardDrawn { player, deck, text });
        let state = client.state().game.clone().unwrap();
        client.receive(ServerMessage::GameUpdated { events, state });
    }),
    ("about to leave, with messages", |client| {
        join(client, |_| {});
        client.click("Mute"); // "Unmute" is longer.
        client.click("Leave");
        for reason in [
            Rejection::BuildEvenly,
            Rejection::TradeLeavesDebt,
            Rejection::NotNow,
        ] {
            client.receive(ServerMessage::Rejected { reason });
        }
    }),
    ("bankrupt", |client| {
        join(client, |game| {
            game.players[0].is_out = true;
            game.current_player = game.players[1].id;
        });
    }),
    ("the end", |client| {
        let winner = client.other;
        join(client, |game| game.phase = Phase::Over { winner });
        let (ready, players) = (4, 5);
        client.receive(ServerMessage::RematchStatus { ready, players });
    }),
    ("the connection is lost in a game", |client| {
        join(client, |_| {});
        client.network(NetworkEvent::Disconnected);
    }),
];

fn problems_of(scenes: &[Scene]) -> Vec<String> {
    let mut problems = vec![];
    for (name, go_there) in scenes {
        let mut client = Client::in_window();
        client.sign_in();
        go_there(&mut client);
        client.wait(1.0);
        assert!(!items(&mut client).is_empty(), "{name} shows nothing");
        for (width, height) in WINDOWS {
            client.resize(width, height);
            for problem in layout_problems(&mut client) {
                problems.push(format!("{width}x{height}, {name}: {problem}"));
            }
        }
    }
    problems
}

#[test]
fn everything_fits_in_every_window() {
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get());
    let problems: Vec<_> = std::thread::scope(|scope| {
        let parts = SCENES.chunks(SCENES.len().div_ceil(threads));
        let parts: Vec<_> = parts
            .map(|scenes| scope.spawn(|| problems_of(scenes)))
            .collect();
        let parts = parts.into_iter().map(|part| part.join().unwrap());
        parts.flatten().collect()
    });
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn the_mouse_finds_the_tiles_in_every_window() {
    let mut client = Client::in_window();
    client.sign_in();
    join(&mut client, |_| {});
    for (width, height) in WINDOWS {
        client.resize(width, height);
        for tile in 0..client.state().game.as_ref().unwrap().board.len() {
            let center = client.tile_on_screen(tile);
            client.point_at(center);
            assert_eq!(client.state().hovered_tile, Some(tile));
        }
        client.point_at(Vec2::ONE);
        assert_eq!(client.state().hovered_tile, None);
    }
}

#[test]
fn a_tile_is_managed_with_the_mouse() {
    let mut client = Client::in_window();
    client.sign_in();
    join(&mut client, |_| {});
    client.click_tile(39);
    assert_eq!(client.state().selected_tile, Some(39));
    client.click("Sell");
    let position = 39;
    assert_eq!(client.sent(), [ClientMessage::SellHouse { position }]);
    // The button isn't part of the board, so the tile is still the same.
    assert_eq!(client.state().selected_tile, Some(39));
}

#[test]
fn a_game_is_joined_with_mouse_and_keyboard() {
    let mut client = Client::in_window();
    for letter in ["A", "n", "n"] {
        client.press(KeyCode::KeyA, Key::Character(letter.into()));
    }
    let address = client.place_of("AddressInput");
    client.click_at(address);
    for letter in ["m", "y", "-", "p", "c"] {
        client.press(KeyCode::KeyA, Key::Character(letter.into()));
    }
    client.click("Connect");
    let login = Login {
        address: "my-pc:8080".to_owned(),
        name: "Ann".to_owned(),
    };
    assert_eq!(client.logins(), [login]);
    client.sign_in();
    client.click("3");
    client.click("Join game");
    assert_eq!(client.sent(), [ClientMessage::JoinQueue { players: 3 }]);
}

#[test]
fn buttons_react_to_the_mouse() {
    let mut client = Client::in_window();
    client.sign_in();
    let button = |item: &Item| item.label == "[Join game]";
    let button = items(&mut client).into_iter().find(button).unwrap();
    let color = |client: &Client| {
        let background = client.app.world().get::<BackgroundColor>(button.entity);
        background.unwrap().0
    };
    let idle = color(&client);
    client.point_at(button.area.center());
    assert_ne!(color(&client), idle);
    client.point_at(Vec2::ONE);
    assert_eq!(color(&client), idle);
}
