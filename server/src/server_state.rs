use crate::client::{Client, Outbox};
use crate::rules::Game;
use crate::session::{roll_dice, Session, TimeLimits};
use shared::protocol::{ClientMessage, GameEvent, Rejection, ServerMessage, PLAYERS_PER_GAME};
use std::collections::HashMap;
use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use uuid::Uuid;

/// All players and games.
///
/// The lock is never held while waiting on a client: it is a blocking mutex
/// and nothing here is async. The current time is always passed in, so that
/// tests don't have to wait.
#[derive(Debug, Default)]
pub(crate) struct ServerState {
    lobby: Mutex<Lobby>,
}

impl ServerState {
    /// Welcomes a player, back into their game if the token allows it.
    pub(crate) fn hello(
        &self,
        name: &str,
        token: Option<Uuid>,
        outbox: Outbox,
        now: Instant,
    ) -> Client {
        self.lobby().hello(name, token, outbox, now)
    }

    /// Does what a player asks for, or tells them why not.
    pub(crate) fn handle(&self, client: &Client, message: ClientMessage, now: Instant) {
        if let Err(reason) = self.lobby().handle(client, message, now) {
            log::debug!("Rejected a message from player {}: {reason:?}", client.id);
            client.outbox.send(&ServerMessage::Rejected { reason });
        }
    }

    /// Must run whenever a connection ends, whatever the reason.
    pub(crate) fn connection_lost(&self, outbox: &Outbox, now: Instant) {
        self.lobby().connection_lost(outbox, now);
    }

    /// Enforces the time limits. Must run regularly.
    pub(crate) fn tick(&self, now: Instant) {
        self.lobby().tick(now);
    }

    /// Number of players waiting and of games.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let lobby = self.lobby();
        let waiting = lobby.queues.values().map(Vec::len).sum();
        (waiting, lobby.sessions.len())
    }

    /// See [`crate::rules::Game::make_broke`].
    #[cfg(test)]
    pub(crate) fn make_broke(&self, player: Uuid, now: Instant) {
        let result = self.lobby().in_session(player, now, |session| {
            session.play(now, |game| {
                game.make_broke(player);
                Ok(vec![])
            })
        });
        result.unwrap();
    }

    fn lobby(&self) -> MutexGuard<'_, Lobby> {
        // A panic in one game must not take the other games down with it.
        self.lobby.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Default)]
struct Lobby {
    /// Players waiting for a game, by number of players they want in it.
    queues: HashMap<usize, Vec<Client>>,
    sessions: Vec<Session>,
    limits: TimeLimits,
}

impl Lobby {
    fn hello(&mut self, name: &str, token: Option<Uuid>, outbox: Outbox, now: Instant) -> Client {
        let resumed = token.and_then(|token| {
            self.sessions.iter_mut().find_map(|session| {
                let player = session.player_with_token(token)?;
                session.reconnect(player, outbox.clone(), now)
            })
        });
        resumed.unwrap_or_else(|| {
            let client = Client {
                id: Uuid::new_v4(),
                token: Uuid::new_v4(),
                name: name.to_owned(),
                outbox,
            };
            client.outbox.send(&ServerMessage::Welcome {
                player: client.id,
                token: client.token,
            });
            client
        })
    }

    fn handle(
        &mut self,
        client: &Client,
        message: ClientMessage,
        now: Instant,
    ) -> Result<(), Rejection> {
        let player = client.id;
        match message {
            ClientMessage::Hello { .. } => Err(Rejection::AlreadyIdentified),
            ClientMessage::JoinQueue { players } => self.join_queue(client, players, now),
            // The game may have started before this message arrived.
            ClientMessage::LeaveQueue if self.session_of(player).is_some() => {
                Err(Rejection::AlreadyInGame)
            }
            ClientMessage::LeaveQueue => {
                self.leave_queue(|waiting| waiting.id == player);
                client.outbox.send(&ServerMessage::QueueLeft);
                Ok(())
            }
            ClientMessage::LeaveGame => {
                self.leave_game(player, now);
                client.outbox.send(&ServerMessage::GameLeft);
                Ok(())
            }
            ClientMessage::Rematch => self.in_session(player, now, |s| s.ask_rematch(player)),
            message => self.in_session(player, now, |session| {
                session.play(now, |game| play(game, player, message))
            }),
        }
    }

    /// Queues a player, and starts their game once enough are waiting.
    fn join_queue(
        &mut self,
        client: &Client,
        players: usize,
        now: Instant,
    ) -> Result<(), Rejection> {
        if !PLAYERS_PER_GAME.contains(&players) {
            return Err(Rejection::InvalidPlayerCount);
        }
        if self.queues.values().flatten().any(|c| c.id == client.id) {
            return Err(Rejection::AlreadyInQueue);
        }
        if let Some(index) = self.session_of(client.id) {
            if !self.sessions[index].is_over() {
                return Err(Rejection::AlreadyInGame);
            }
            self.leave_game(client.id, now);
        }

        let queue = self.queues.entry(players).or_default();
        queue.push(client.clone());
        if queue.len() == players {
            let clients = mem::take(queue);
            self.sessions
                .push(Session::start(clients, self.limits, now));
        } else {
            announce_queue(queue, players);
        }
        Ok(())
    }

    fn leave_queue(&mut self, is_leaving: impl Fn(&Client) -> bool) {
        for (&players, queue) in &mut self.queues {
            let before = queue.len();
            queue.retain(|client| !is_leaving(client));
            if queue.len() < before {
                announce_queue(queue, players);
            }
        }
    }

    fn leave_game(&mut self, player: Uuid, now: Instant) {
        if let Some(index) = self.session_of(player) {
            self.sessions[index].leave(player, now);
            self.settle(index, now);
        }
    }

    fn connection_lost(&mut self, outbox: &Outbox, now: Instant) {
        self.leave_queue(|client| client.outbox.is_same_connection(outbox));
        for index in (0..self.sessions.len()).rev() {
            self.sessions[index].connection_lost(outbox, now);
            self.settle(index, now);
        }
    }

    fn tick(&mut self, now: Instant) {
        for index in (0..self.sessions.len()).rev() {
            self.sessions[index].tick(now);
            self.settle(index, now);
        }
    }

    /// Runs `action` on the game the player is in.
    fn in_session(
        &mut self,
        player: Uuid,
        now: Instant,
        action: impl FnOnce(&mut Session) -> Result<(), Rejection>,
    ) -> Result<(), Rejection> {
        let index = self.session_of(player).ok_or(Rejection::NotInGame)?;
        action(&mut self.sessions[index])?;
        self.settle(index, now);
        Ok(())
    }

    /// Replaces a game with its rematch, or drops it once it can't have one.
    /// Must run after every change to a session. The last session may move to
    /// `index`, so go backwards when settling several of them.
    fn settle(&mut self, index: usize, now: Instant) {
        if let Some(clients) = self.sessions[index].take_rematch() {
            self.sessions[index] = Session::start(clients, self.limits, now);
        } else if self.sessions[index].is_finished() {
            self.sessions.swap_remove(index);
        }
    }

    fn session_of(&self, player: Uuid) -> Option<usize> {
        self.sessions.iter().position(|session| session.has(player))
    }
}

/// Does what a player asks for in their game.
fn play(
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
        | ClientMessage::LeaveQueue
        | ClientMessage::LeaveGame
        | ClientMessage::Rematch => Err(Rejection::NotNow),
    }
}

fn announce_queue(queue: &[Client], players: usize) {
    for client in queue {
        client.outbox.send(&ServerMessage::QueueStatus {
            waiting: queue.len(),
            players,
        });
    }
}
