use crate::client::{Client, Outbox};
use crate::room::{random_code, Room};
use crate::rules::Game;
use crate::session::{roll_dice, Session, TimeLimits};
use shared::protocol::{
    clean_code, ClientMessage, GameEvent, Rejection, ServerMessage, PLAYERS_PER_GAME,
};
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

    /// Number of players in the queue and of games.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let lobby = self.lobby();
        let waiting = lobby.queues.values().map(Vec::len).sum();
        (waiting, lobby.sessions.len())
    }

    /// Number of private games that have not started.
    #[cfg(test)]
    pub(crate) fn room_count(&self) -> usize {
        self.lobby().rooms.len()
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
    /// Private games that have not started. A player is never in more than one
    /// queue, room or running game.
    rooms: Vec<Room>,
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
            // The server may not have noticed yet that the old connection died.
            // Nobody should wait for a player who isn't there.
            self.stop_waiting(|waiting| Some(waiting.token) == token);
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
            ClientMessage::CreateRoom => self.create_room(client, now),
            ClientMessage::JoinRoom { code } => self.join_room(client, &code, now),
            ClientMessage::StartRoom => self.start_room(player, now),
            // The game may have started before this message arrived.
            ClientMessage::StopWaiting if self.session_of(player).is_some() => {
                Err(Rejection::AlreadyInGame)
            }
            ClientMessage::StopWaiting => {
                self.stop_waiting(|waiting| waiting.id == player);
                client.outbox.send(&ServerMessage::WaitingStopped);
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
        self.check_free(client.id)?;
        self.leave_game(client.id, now);

        let queue = self.queues.entry(players).or_default();
        queue.push(client.clone());
        if queue.len() == players {
            let clients = mem::take(queue);
            self.sessions
                .push(Session::start(clients, None, self.limits, now));
        } else {
            announce_queue(queue, players);
        }
        Ok(())
    }

    /// Opens a private game with this player as the host.
    fn create_room(&mut self, client: &Client, now: Instant) -> Result<(), Rejection> {
        self.check_free(client.id)?;
        self.leave_game(client.id, now);
        let mut code = random_code();
        while self.room_with(&code).is_some() || self.has_started(&code) {
            code = random_code();
        }
        self.rooms.push(Room::open(code, client.clone()));
        Ok(())
    }

    fn join_room(&mut self, client: &Client, code: &str, now: Instant) -> Result<(), Rejection> {
        self.check_free(client.id)?;
        let code = clean_code(code).ok_or(Rejection::NoSuchRoom)?;
        let Some(index) = self.room_with(&code) else {
            return Err(if self.has_started(&code) {
                Rejection::RoomStarted
            } else {
                Rejection::NoSuchRoom
            });
        };
        if self.rooms[index].is_full() {
            return Err(Rejection::RoomFull);
        }
        self.leave_game(client.id, now);
        self.rooms[index].join(client.clone());
        Ok(())
    }

    /// Starts the private game that this player is the host of.
    fn start_room(&mut self, player: Uuid, now: Instant) -> Result<(), Rejection> {
        let index = self.rooms.iter().position(|room| room.has(player));
        let index = index.ok_or(Rejection::NotInRoom)?;
        self.rooms[index].check_start(player)?;
        let (code, clients) = self.rooms.swap_remove(index).into_parts();
        self.sessions
            .push(Session::start(clients, Some(code), self.limits, now));
        Ok(())
    }

    /// Whether a player can wait for a new game. They can if they are still in
    /// one that is over, which they then have to leave.
    fn check_free(&self, player: Uuid) -> Result<(), Rejection> {
        if self.queues.values().flatten().any(|c| c.id == player) {
            return Err(Rejection::AlreadyInQueue);
        }
        if self.rooms.iter().any(|room| room.has(player)) {
            return Err(Rejection::AlreadyInRoom);
        }
        let session = self.session_of(player).map(|index| &self.sessions[index]);
        if session.is_some_and(|session| !session.is_over()) {
            return Err(Rejection::AlreadyInGame);
        }
        Ok(())
    }

    fn room_with(&self, code: &str) -> Option<usize> {
        self.rooms.iter().position(|room| room.code() == code)
    }

    /// Whether a private game with this code is being played.
    fn has_started(&self, code: &str) -> bool {
        let mut codes = self.sessions.iter().map(Session::code);
        codes.any(|started| started == Some(code))
    }

    /// Takes players out of the queues and the private games that have not
    /// started, and drops those that are empty.
    fn stop_waiting(&mut self, is_leaving: impl Fn(&Client) -> bool) {
        for room in &mut self.rooms {
            room.remove(&is_leaving);
        }
        self.rooms.retain(|room| !room.is_empty());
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
        self.stop_waiting(|client| client.outbox.is_same_connection(outbox));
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
            let code = self.sessions[index].code().map(str::to_owned);
            self.sessions[index] = Session::start(clients, code, self.limits, now);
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
        | ClientMessage::CreateRoom
        | ClientMessage::JoinRoom { .. }
        | ClientMessage::StartRoom
        | ClientMessage::StopWaiting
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
