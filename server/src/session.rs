use crate::client::{Client, Outbox};
use crate::rules::{Decks, Game};
use shared::maps::map1::MAP1;
use shared::protocol::{encode, GameEvent, GameSnapshot, PlayerSnapshot, Rejection, ServerMessage};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How long players can take.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TimeLimits {
    /// For each roll or other decision, before the server plays for them.
    pub(crate) turn: Duration,
    /// To answer a trade, if their turn doesn't take longer anyway.
    pub(crate) trade: Duration,
    /// For an auction without any bids.
    pub(crate) auction: Duration,
    /// To outbid someone, if the auction doesn't take longer anyway.
    pub(crate) bid: Duration,
    /// To come back after losing the connection, before they leave the game.
    pub(crate) reconnect: Duration,
}

impl Default for TimeLimits {
    fn default() -> Self {
        Self {
            turn: Duration::from_secs(60),
            trade: Duration::from_secs(30),
            auction: Duration::from_secs(20),
            bid: Duration::from_secs(10),
            reconnect: Duration::from_secs(60),
        }
    }
}

#[derive(Debug)]
enum Presence {
    Here(Outbox),
    /// Lost the connection, and may come back.
    Away {
        since: Instant,
    },
    Gone,
}

/// A player's place in a game. Seats are in the same order as in [`Game`].
#[derive(Debug)]
struct Seat {
    id: Uuid,
    token: Uuid,
    name: String,
    presence: Presence,
    wants_rematch: bool,
}

/// A game and the people playing it, from its start until everyone has left or
/// a rematch begins.
#[derive(Debug)]
pub(crate) struct Session {
    id: Uuid,
    /// What others typed to join, if it is a private game.
    code: Option<String>,
    game: Game,
    seats: Vec<Seat>,
    limits: TimeLimits,
    turn_deadline: Instant,
}

impl Session {
    pub(crate) fn start(
        clients: Vec<Client>,
        code: Option<String>,
        limits: TimeLimits,
        now: Instant,
    ) -> Self {
        let ids: Vec<Uuid> = clients.iter().map(|client| client.id).collect();
        let first = rand::random_range(0..ids.len());
        let decks = Decks::shuffled(&mut rand::rng());
        let session = Self {
            id: Uuid::new_v4(),
            code,
            game: Game::new(&ids, MAP1.clone(), decks, first),
            seats: clients
                .into_iter()
                .map(|client| Seat {
                    id: client.id,
                    token: client.token,
                    name: client.name,
                    presence: Presence::Here(client.outbox),
                    wants_rematch: false,
                })
                .collect(),
            limits,
            turn_deadline: now + limits.turn,
        };
        log::debug!("Game {} started with {} players", session.id, ids.len());
        session.broadcast(&ServerMessage::GameJoined {
            state: session.snapshot(now),
        });
        session
    }

    pub(crate) fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    pub(crate) fn is_over(&self) -> bool {
        self.game.is_over()
    }

    /// Whether this player is in the game, connected or not.
    pub(crate) fn has(&self, player: Uuid) -> bool {
        self.seat(player).is_some()
    }

    /// The player who can reconnect with this token.
    pub(crate) fn player_with_token(&self, token: Uuid) -> Option<Uuid> {
        self.seats
            .iter()
            .find(|seat| seat.token == token && !matches!(seat.presence, Presence::Gone))
            .map(|seat| seat.id)
    }

    /// Applies an action to the game, and tells everyone what it did.
    pub(crate) fn play(
        &mut self,
        now: Instant,
        action: impl FnOnce(&mut Game) -> Result<Vec<GameEvent>, Rejection>,
    ) -> Result<(), Rejection> {
        let events = action(&mut self.game)?;
        self.publish(events, now);
        Ok(())
    }

    /// Takes a player out for good.
    pub(crate) fn leave(&mut self, player: Uuid, now: Instant) {
        let was_over = self.is_over();
        if let Some(seat) = self.seat_mut(player) {
            seat.presence = Presence::Gone;
        }
        let events = self.game.leave(player);
        if was_over {
            self.announce_rematch();
        } else {
            self.publish(events, now);
        }
    }

    /// Handles the end of a connection, if it belongs to one of the seats.
    pub(crate) fn connection_lost(&mut self, outbox: &Outbox, now: Instant) {
        let is_theirs = |seat: &&mut Seat| matches!(&seat.presence, Presence::Here(o) if o.is_same_connection(outbox));
        let is_over = self.is_over();
        let Some(seat) = self.seats.iter_mut().find(is_theirs) else {
            return;
        };
        let player = seat.id;
        if is_over {
            self.leave(player, now);
        } else {
            seat.presence = Presence::Away { since: now };
            self.publish(vec![GameEvent::PlayerDisconnected { player }], now);
        }
    }

    /// Puts a player back in their seat on a new connection.
    pub(crate) fn reconnect(
        &mut self,
        player: Uuid,
        outbox: Outbox,
        now: Instant,
    ) -> Option<Client> {
        let seat = self.seat_mut(player)?;
        let old = std::mem::replace(&mut seat.presence, Presence::Here(outbox.clone()));
        if let Presence::Here(old) = old {
            // The server has not noticed yet that the old connection died.
            old.close();
        }
        let client = Client {
            id: seat.id,
            token: seat.token,
            name: seat.name.clone(),
            outbox,
        };
        client.outbox.send(&ServerMessage::Welcome {
            player: client.id,
            token: client.token,
        });
        client.outbox.send(&ServerMessage::GameJoined {
            state: self.snapshot(now),
        });
        self.publish(vec![GameEvent::PlayerReconnected { player }], now);
        Some(client)
    }

    /// Plays for whoever takes too long, and lets go of who doesn't come back.
    pub(crate) fn tick(&mut self, now: Instant) {
        let expired: Vec<Uuid> = self
            .seats
            .iter()
            .filter(|seat| {
                matches!(seat.presence, Presence::Away { since } if now >= since + self.limits.reconnect)
            })
            .map(|seat| seat.id)
            .collect();
        for player in expired {
            self.leave(player, now);
        }
        if !self.is_over() && now >= self.turn_deadline {
            let played = self.play(now, |game| game.time_out(roll_dice()));
            debug_assert!(played.is_ok());
        }
    }

    /// Records that a player wants to play again.
    pub(crate) fn ask_rematch(&mut self, player: Uuid) -> Result<(), Rejection> {
        if !self.is_over() {
            return Err(Rejection::NotNow);
        }
        if let Some(seat) = self.seat_mut(player) {
            seat.wants_rematch = true;
        }
        self.announce_rematch();
        Ok(())
    }

    /// Whether the game is over and can't have a rematch any more.
    pub(crate) fn is_finished(&self) -> bool {
        self.is_over() && self.rematch_votes().1 < 2
    }

    /// Everyone still here, if they all want a rematch.
    pub(crate) fn take_rematch(&mut self) -> Option<Vec<Client>> {
        let (ready, players) = self.rematch_votes();
        if !self.is_over() || players < 2 || ready < players {
            return None;
        }
        let clients = self.seats.drain(..).filter_map(|seat| match seat.presence {
            Presence::Here(outbox) => Some(Client {
                id: seat.id,
                token: seat.token,
                name: seat.name,
                outbox,
            }),
            Presence::Away { .. } | Presence::Gone => None,
        });
        Some(clients.collect())
    }

    /// How many players want a rematch, out of those who are still here.
    fn rematch_votes(&self) -> (usize, usize) {
        let here = || {
            self.seats
                .iter()
                .filter(|seat| matches!(seat.presence, Presence::Here(_)))
        };
        (
            here().filter(|seat| seat.wants_rematch).count(),
            here().count(),
        )
    }

    fn announce_rematch(&self) {
        let (ready, players) = self.rematch_votes();
        self.broadcast(&ServerMessage::RematchStatus { ready, players });
    }

    /// Tells everyone what happened. Must be called after every change.
    fn publish(&mut self, events: Vec<GameEvent>, now: Instant) {
        log::debug!("Game {}: {events:?}", self.id);
        for event in &events {
            self.turn_deadline = match event {
                GameEvent::TurnStarted { .. }
                | GameEvent::BuyOffered { .. }
                | GameEvent::PaymentDue { .. } => now + self.limits.turn,
                GameEvent::AuctionStarted { .. } => now + self.limits.auction,
                GameEvent::BidPlaced { .. } => self.turn_deadline.max(now + self.limits.bid),
                GameEvent::TradeOffered { .. } => self.turn_deadline.max(now + self.limits.trade),
                _ => continue,
            };
        }
        self.broadcast(&ServerMessage::GameUpdated {
            events,
            state: self.snapshot(now),
        });
        if self.is_over() {
            // There is no game left to come back to.
            for seat in &mut self.seats {
                if matches!(seat.presence, Presence::Away { .. }) {
                    seat.presence = Presence::Gone;
                }
            }
            self.announce_rematch();
        }
    }

    fn broadcast(&self, message: &ServerMessage) {
        let line = encode(message);
        for seat in &self.seats {
            if let Presence::Here(outbox) = &seat.presence {
                outbox.send_line(line.clone());
            }
        }
    }

    fn snapshot(&self, now: Instant) -> GameSnapshot {
        let players = self.game.players().iter().zip(&self.seats);
        GameSnapshot {
            players: players
                .map(|(player, seat)| PlayerSnapshot {
                    id: player.id,
                    name: seat.name.clone(),
                    money: player.money,
                    position: player.position,
                    jail_turns: player.jail_turns,
                    jail_cards: player.jail_cards.len() as u8,
                    is_out: player.is_out,
                    is_connected: matches!(seat.presence, Presence::Here(_)),
                })
                .collect(),
            board: self.game.board().to_vec(),
            current_player: self.game.current_player(),
            phase: self.game.phase().clone(),
            trade: self.game.trade().cloned(),
            trades_left: self.game.trades_left(),
            time_left_ms: self
                .turn_deadline
                .saturating_duration_since(now)
                .as_millis() as u64,
        }
    }

    fn seat(&self, player: Uuid) -> Option<&Seat> {
        self.seats
            .iter()
            .find(|seat| seat.id == player && !matches!(seat.presence, Presence::Gone))
    }

    fn seat_mut(&mut self, player: Uuid) -> Option<&mut Seat> {
        self.seats
            .iter_mut()
            .find(|seat| seat.id == player && !matches!(seat.presence, Presence::Gone))
    }
}

pub(crate) fn roll_dice() -> (u8, u8) {
    (rand::random_range(1..=6), rand::random_range(1..=6))
}
