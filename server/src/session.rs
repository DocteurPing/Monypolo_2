use crate::client::{Client, Outbox, Participant};
use crate::computer;
use crate::rules::{Decks, Game};
use shared::maps::map1::MAP1;
use shared::protocol::{
    encode, ClientMessage, GameEvent, GameSnapshot, Phase, PlayerSnapshot, Rejection, ServerMessage,
};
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
    /// How long computer players wait before everything they do, so that people
    /// can follow. Has to be shorter than the others.
    pub(crate) computer: Duration,
    /// The same for auctions, where a lot of bids follow each other.
    pub(crate) computer_bid: Duration,
}

impl Default for TimeLimits {
    fn default() -> Self {
        Self {
            turn: Duration::from_secs(60),
            trade: Duration::from_secs(30),
            auction: Duration::from_secs(20),
            bid: Duration::from_secs(10),
            reconnect: Duration::from_secs(60),
            // About as long as the dice and the token need on screen.
            computer: Duration::from_millis(1500),
            computer_bid: Duration::from_millis(800),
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
    /// Never leaves, and needs no messages.
    Computer,
}

/// A player's place in a game. Seats are in the same order as in [`Game`].
#[derive(Debug)]
struct Seat {
    id: Uuid,
    /// To come back with. Computer players have none.
    token: Option<Uuid>,
    name: String,
    presence: Presence,
    wants_rematch: bool,
}

impl Seat {
    fn new(player: Participant) -> Self {
        match player {
            Participant::Person(client) => Seat {
                id: client.id,
                token: Some(client.token),
                name: client.name,
                presence: Presence::Here(client.outbox),
                wants_rematch: false,
            },
            Participant::Computer { id, name } => Seat {
                id,
                token: None,
                name,
                presence: Presence::Computer,
                wants_rematch: true,
            },
        }
    }

    /// Whoever would take part in a rematch, if they are still around.
    fn into_participant(self) -> Option<Participant> {
        let (id, name) = (self.id, self.name);
        match self.presence {
            Presence::Here(outbox) => Some(Participant::Person(Client {
                id,
                token: self.token?,
                name,
                outbox,
            })),
            Presence::Computer => Some(Participant::Computer { id, name }),
            Presence::Away { .. } | Presence::Gone => None,
        }
    }

    fn is_computer(&self) -> bool {
        matches!(self.presence, Presence::Computer)
    }

    /// Whether this is a person who sees what happens.
    fn is_watching(&self) -> bool {
        matches!(self.presence, Presence::Here(_))
    }
}

/// What a computer player is about to do.
#[derive(Debug)]
struct Plan {
    player: Uuid,
    message: ClientMessage,
    at: Instant,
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
    /// Made anew after every change, so it always fits the game. As long as there
    /// is one, nobody takes too long.
    plan: Option<Plan>,
}

impl Session {
    pub(crate) fn start(
        players: Vec<Participant>,
        code: Option<String>,
        limits: TimeLimits,
        now: Instant,
    ) -> Self {
        let ids: Vec<Uuid> = players.iter().map(Participant::id).collect();
        let first = rand::random_range(0..ids.len());
        let decks = Decks::shuffled(&mut rand::rng());
        let mut session = Self {
            id: Uuid::new_v4(),
            code,
            game: Game::new(&ids, MAP1.clone(), decks, first),
            seats: players.into_iter().map(Seat::new).collect(),
            limits,
            turn_deadline: now + limits.turn,
            plan: None,
        };
        log::debug!("Game {} started with {} players", session.id, ids.len());
        let state = session.snapshot(now);
        session.plan = session.next_plan(&state, now);
        session.broadcast(&ServerMessage::GameJoined { state });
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
            .find(|seat| seat.token == Some(token) && !matches!(seat.presence, Presence::Gone))
            .map(|seat| seat.id)
    }

    /// Does what a player asks for, whether it is a person or the computer.
    pub(crate) fn act(
        &mut self,
        player: Uuid,
        message: ClientMessage,
        now: Instant,
    ) -> Result<(), Rejection> {
        self.play(now, |game| perform(game, player, message))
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
        let token = seat.token?;
        let old = std::mem::replace(&mut seat.presence, Presence::Here(outbox.clone()));
        if let Presence::Here(old) = old {
            // The server has not noticed yet that the old connection died.
            old.close();
        }
        let client = Client {
            id: seat.id,
            token,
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

    /// Plays for the computer players and for whoever takes too long, and lets go
    /// of who doesn't come back.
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
        if let Some(plan) = self.plan.take_if(|plan| now >= plan.at) {
            let played = self.act(plan.player, plan.message, now);
            // If it happens anyway, the time limit of the turn gets them out.
            debug_assert!(played.is_ok(), "the computer made a mistake: {played:?}");
        }
        if !self.is_over() && self.plan.is_none() && now >= self.turn_deadline {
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

    /// Whether the game is over and can't have a rematch any more. Computer
    /// players don't play on their own.
    pub(crate) fn is_finished(&self) -> bool {
        let is_anyone_here = self.seats.iter().any(Seat::is_watching);
        self.is_over() && (!is_anyone_here || self.rematch_votes().1 < 2)
    }

    /// Everyone still here, if they all want a rematch.
    pub(crate) fn take_rematch(&mut self) -> Option<Vec<Participant>> {
        let (ready, players) = self.rematch_votes();
        if !self.is_over() || self.is_finished() || ready < players {
            return None;
        }
        let players = self.seats.drain(..);
        Some(players.filter_map(Seat::into_participant).collect())
    }

    /// How many players want a rematch, out of those who are still here.
    fn rematch_votes(&self) -> (usize, usize) {
        let here = || {
            let seats = self.seats.iter();
            seats.filter(|seat| seat.is_watching() || seat.is_computer())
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
    fn publish(&mut self, mut events: Vec<GameEvent>, now: Instant) {
        if !self.is_over() && !self.is_a_person_playing() {
            events.extend(self.game.end_early());
        }
        log::debug!("Game {}: {events:?}", self.id);
        for event in &events {
            self.turn_deadline = match event {
                GameEvent::TurnStarted { .. }
                | GameEvent::BuyOffered { .. }
                | GameEvent::PaymentDue { .. } => now + self.limits.turn,
                GameEvent::AuctionStarted { .. } => now + self.limits.auction,
                GameEvent::BidPlaced { .. } => self.turn_deadline.max(now + self.limits.bid),
                // They have nothing else to do during their turn.
                GameEvent::TradeOffered { trade } if self.is_computer(trade.from) => {
                    now + self.limits.trade
                }
                GameEvent::TradeOffered { .. } => self.turn_deadline.max(now + self.limits.trade),
                _ => continue,
            };
        }
        let state = self.snapshot(now);
        self.plan = self.next_plan(&state, now);
        self.broadcast(&ServerMessage::GameUpdated { events, state });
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

    /// What the computer players do next, if the game is waiting for one of them.
    fn next_plan(&self, state: &GameSnapshot, now: Instant) -> Option<Plan> {
        // In an auction, everyone gets to bid in turn. And whoever offered a trade
        // only takes it back if the other one doesn't answer.
        let last = match state.phase {
            Phase::Auction {
                bidder: Some(bidder),
                ..
            } => bidder,
            _ => state.current_player,
        };
        let last = self.seats.iter().position(|seat| seat.id == last)?;
        let (before, after) = self.seats.split_at(last + 1);
        let mut computers = after.iter().chain(before).filter(|seat| seat.is_computer());
        let (player, message) = computers.find_map(|seat| {
            let message = computer::decide(state, seat.id, &mut rand::rng())?;
            Some((seat.id, message))
        })?;
        // What others do in the meantime must not hold them up, for example with
        // a connection that comes and goes.
        let is_same = |plan: &&Plan| plan.player == player && plan.message == message;
        let at = match (self.plan.as_ref().filter(is_same), &message) {
            (Some(plan), _) => plan.at,
            (_, ClientMessage::Bid { .. } | ClientMessage::PassAuction) => {
                now + self.limits.computer_bid
            }
            // Nobody has answered by then.
            (_, ClientMessage::WithdrawTrade) => self.turn_deadline,
            _ => now + self.limits.computer,
        };
        Some(Plan {
            player,
            message,
            at,
        })
    }

    /// Whether a person is still in the game. They may have lost the connection.
    fn is_a_person_playing(&self) -> bool {
        let mut players = self.game.players().iter().zip(&self.seats);
        players.any(|(player, seat)| !player.is_out && !seat.is_computer())
    }

    fn is_computer(&self, player: Uuid) -> bool {
        self.seat(player).is_some_and(Seat::is_computer)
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
                    is_computer: seat.is_computer(),
                    money: player.money,
                    position: player.position,
                    jail_turns: player.jail_turns,
                    jail_cards: player.jail_cards.len() as u8,
                    is_out: player.is_out,
                    is_connected: seat.is_watching() || seat.is_computer(),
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

/// Does what a player asks for in their game.
pub(crate) fn perform(
    game: &mut Game,
    player: Uuid,
    message: ClientMessage,
) -> Result<Vec<GameEvent>, Rejection> {
    match message {
        ClientMessage::Roll => game.roll(player, roll_dice()),
        ClientMessage::Buy => game.buy(player),
        ClientMessage::Decline => game.decline(player),
        ClientMessage::PayJailFine => game.pay_jail_fine(player),
        ClientMessage::UseJailCard => game.use_jail_card(player),
        ClientMessage::Build { position } => game.build(player, position),
        ClientMessage::SellHouse { position } => game.sell_house(player, position),
        ClientMessage::Mortgage { position } => game.mortgage(player, position),
        ClientMessage::LiftMortgage { position } => game.lift_mortgage(player, position),
        ClientMessage::Bid { amount } => game.bid(player, amount),
        ClientMessage::PassAuction => game.pass_auction(player),
        ClientMessage::OfferTrade { to, give, take } => game.offer_trade(player, to, give, take),
        ClientMessage::AnswerTrade { id, accept } => game.answer_trade(player, id, accept),
        ClientMessage::WithdrawTrade => game.withdraw_trade(player),
        #[cfg(debug_assertions)]
        ClientMessage::DebugTakeAllProperties => game.debug_take_all_properties(player),
        // These are not about the game itself.
        ClientMessage::Hello { .. }
        | ClientMessage::JoinQueue { .. }
        | ClientMessage::CreateRoom
        | ClientMessage::JoinRoom { .. }
        | ClientMessage::AddComputer
        | ClientMessage::RemoveComputer { .. }
        | ClientMessage::StartRoom
        | ClientMessage::StopWaiting
        | ClientMessage::LeaveGame
        | ClientMessage::Rematch => Err(Rejection::NotNow),
    }
}

fn roll_dice() -> (u8, u8) {
    (rand::random_range(1..=6), rand::random_range(1..=6))
}
