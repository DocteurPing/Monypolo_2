//! What happens if players send anything at any time.

use super::server_state_tests::{Player, World};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use shared::protocol::{
    decode, encode, ClientMessage, GameSnapshot, ServerMessage, TradeItems, PROTOCOL_VERSION,
};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use uuid::Uuid;

/// A number that may be possible, or at the edge of what there is.
fn number(rng: &mut StdRng) -> u32 {
    match rng.random_range(0..10) {
        0 => u32::MAX - rng.random_range(0..3),
        1 => 0,
        _ => rng.random_range(0..400),
    }
}

/// A tile, or a position that is not on the board.
fn position(rng: &mut StdRng) -> usize {
    match rng.random_range(0..20) {
        0 => usize::MAX,
        1 => 40,
        _ => rng.random_range(0..40),
    }
}

fn items(rng: &mut StdRng) -> TradeItems {
    TradeItems {
        money: if rng.random() { number(rng) } else { 0 },
        tiles: (0..rng.random_range(0u32..6).saturating_sub(3))
            .map(|_| position(rng))
            .collect(),
        jail_cards: if rng.random_ratio(1, 10) { 255 } else { 0 },
    }
}

/// Any message there is, with anything in it.
pub(super) fn message(rng: &mut StdRng, ids: &[Uuid], codes: &[String]) -> ClientMessage {
    let position = position(rng);
    match rng.random_range(0..64) {
        0 => ClientMessage::Hello {
            protocol: PROTOCOL_VERSION,
            name: "Again".to_owned(),
            token: None,
        },
        1..=3 => ClientMessage::JoinQueue {
            players: rng.random_range(0..4),
        },
        4 => ClientMessage::JoinQueue {
            players: usize::MAX,
        },
        5 => ClientMessage::CreateRoom,
        6..=7 => ClientMessage::JoinRoom {
            code: codes
                .get(rng.random_range(0..codes.len() + 1))
                .map_or("?! é".to_owned(), String::clone),
        },
        8 => ClientMessage::StartRoom,
        9 => ClientMessage::StopWaiting,
        10 => ClientMessage::PayJailFine,
        11 => ClientMessage::UseJailCard,
        12..=14 => ClientMessage::Build { position },
        15 => ClientMessage::SellHouse { position },
        16 => ClientMessage::Mortgage { position },
        17 => ClientMessage::LiftMortgage { position },
        18..=22 => ClientMessage::Bid {
            amount: number(rng),
        },
        23..=26 => ClientMessage::PassAuction,
        27..=30 => ClientMessage::OfferTrade {
            to: ids[rng.random_range(0..ids.len())],
            give: items(rng),
            take: items(rng),
        },
        31..=34 => ClientMessage::AnswerTrade {
            id: rng.random_range(0..5),
            accept: rng.random(),
        },
        35 => ClientMessage::WithdrawTrade,
        36 if rng.random_ratio(1, 20) => ClientMessage::LeaveGame,
        37 => ClientMessage::Rematch,
        38..=45 => ClientMessage::Buy,
        46..=48 => ClientMessage::Decline,
        49..=51 => ClientMessage::AddComputer,
        52 => ClientMessage::RemoveComputer {
            player: ids[rng.random_range(0..ids.len())],
        },
        _ => ClientMessage::Roll,
    }
}

/// What a player knows after reading everything they were sent.
#[derive(Default)]
struct Known {
    game: Option<GameSnapshot>,
    code: Option<String>,
    /// The names of all events that ever happened.
    events: Vec<String>,
}

impl Known {
    fn update(&mut self, messages: Vec<ServerMessage>) {
        for message in messages {
            if let ServerMessage::GameUpdated { events, .. } = &message {
                let name = |event| format!("{event:?}").split(' ').next().map(str::to_owned);
                self.events.extend(events.iter().filter_map(name));
            }
            match message {
                ServerMessage::GameJoined { state } | ServerMessage::GameUpdated { state, .. } => {
                    self.game = Some(state);
                }
                ServerMessage::GameLeft => self.game = None,
                ServerMessage::RoomStatus { room } => self.code = Some(room.code),
                _ => {}
            }
        }
    }
}

#[test]
fn anyone_can_send_anything_at_any_time() {
    let mut events = HashSet::new();
    for seed in 0..30 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut world = World::new();
        let mut players: Vec<Player> = (0..7).map(|_| world.connect("Player")).collect();
        let ids: Vec<_> = players.iter().map(|player| player.client.id).collect();
        let mut known: Vec<_> = players.iter().map(|_| Known::default()).collect();
        for _ in 0..3000 {
            let codes: Vec<_> = known.iter().filter_map(|k| k.code.clone()).collect();
            let mut sender = rng.random_range(0..players.len());
            // Most of the time it is someone's turn who can do something.
            if let Some(game) = known[sender].game.as_ref().filter(|_| rng.random()) {
                let current = ids.iter().position(|id| *id == game.current_player);
                sender = current.unwrap_or(sender);
            }
            players[sender].read();
            let game = known[sender].game.as_ref();
            let message = match game.and_then(|game| game.trade.as_ref()) {
                Some(trade) if trade.to == ids[sender] && rng.random() => {
                    let (id, accept) = (trade.id, true);
                    ClientMessage::AnswerTrade { id, accept }
                }
                _ => message(&mut rng, &ids, &codes),
            };
            let sent = encode(&message);
            assert_eq!(decode::<ClientMessage>(&sent).unwrap(), message);
            world.send(&players[sender], message);
            let answer = players[sender].read();
            assert!(!answer.is_empty(), "seed {seed}: no answer to {sent}");
            known[sender].update(answer);

            if rng.random_ratio(1, 200) {
                // The same player on a new connection.
                let token = Some(players[sender].client.token);
                if rng.random() {
                    world.disconnect(&players[sender]);
                }
                players[sender] = world.connect_with("Player", token);
            }
            if rng.random_ratio(1, 50) {
                world.wait(Duration::from_secs(rng.random_range(1..70)));
            }
            for (player, known) in players.iter_mut().zip(&mut known) {
                known.update(player.read());
            }
        }
        // Everyone who is in the same game has been told the same.
        let mut games: HashMap<Vec<Uuid>, HashSet<String>> = HashMap::new();
        for known in &mut known {
            events.extend(known.events.drain(..));
            if let Some(mut game) = known.game.take().filter(|game| !is_over(game)) {
                game.time_left_ms = 0;
                let ids = game.players.iter().map(|player| player.id).collect();
                games.entry(ids).or_default().insert(format!("{game:?}"));
            }
        }
        for (ids, states) in games {
            assert_eq!(states.len(), 1, "seed {seed}: {ids:?} don't agree");
        }
    }
    // Otherwise the games never got far enough to test much.
    for event in [
        "AuctionWon",
        "PaymentDue",
        "TradeDone",
        "PlayerReconnected",
        "GameOver",
    ] {
        assert!(events.contains(event), "{event} never happened");
    }
}

fn is_over(game: &GameSnapshot) -> bool {
    matches!(game.phase, shared::protocol::Phase::Over { .. })
}
