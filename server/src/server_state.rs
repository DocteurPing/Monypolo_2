use crate::rules::{Event, Game};
use crate::wire;
use shared::action::{Action, PlayerIdentifyData};
use shared::list_const::NUMBER_PLAYERS_PER_GAME;
use shared::maps::map1::MAP1;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::{mpsc, Notify};
use uuid::Uuid;

/// Messages a client can be behind by before it is disconnected.
const OUTBOX_CAPACITY: usize = 256;

/// A connected player, and the way to reach them.
#[derive(Debug, Clone)]
pub(crate) struct Client {
    pub(crate) id: Uuid,
    name: String,
    outbox: mpsc::Sender<String>,
    fell_behind: Arc<Notify>,
}

impl Client {
    /// Returns the client and the messages to write to its socket.
    pub(crate) fn new(name: String) -> (Self, mpsc::Receiver<String>) {
        let (outbox, messages) = mpsc::channel(OUTBOX_CAPACITY);
        let client = Self {
            id: Uuid::new_v4(),
            name,
            outbox,
            fell_behind: Arc::new(Notify::new()),
        };
        (client, messages)
    }

    /// Queues a message without ever waiting, so that a client that stopped
    /// reading can't hold up the others. Such a client is flagged instead, see
    /// [`Client::fell_behind`].
    pub(crate) fn send(&self, message: String) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.outbox.try_send(message) {
            self.fell_behind.notify_one();
        }
    }

    /// Resolves once a message had to be dropped because the client reads too
    /// slowly. It has missed events by then, so it must be disconnected.
    pub(crate) async fn fell_behind(&self) {
        self.fell_behind.notified().await;
    }
}

/// A running game and the clients still connected to it.
#[derive(Debug)]
struct Session {
    id: Uuid,
    game: Game,
    clients: Vec<Client>,
}

impl Session {
    fn start(clients: Vec<Client>) -> Self {
        let ids: Vec<Uuid> = clients.iter().map(|client| client.id).collect();
        let first = rand::random_range(0..ids.len());
        let session = Self {
            id: Uuid::new_v4(),
            game: Game::new(&ids, MAP1.clone(), first),
            clients,
        };
        log::debug!("Started a new game with ID: {}", session.id);

        let players: Vec<PlayerIdentifyData> = session
            .clients
            .iter()
            .map(|client| PlayerIdentifyData {
                id: client.id,
                name: client.name.clone(),
            })
            .collect();
        session.broadcast(&wire::game_start(&players));
        session.broadcast(&wire::turn_started(session.game.current_player()));
        session
    }

    fn broadcast(&self, message: &str) {
        for client in &self.clients {
            client.send(message.to_owned());
        }
    }

    fn publish(&self, events: &[Event]) {
        for event in events {
            log::debug!("Game {}: {event:?}", self.id);
            self.broadcast(&wire::event(event));
        }
    }
}

/// Every connected player is in `waiting`, in one session, or in neither once
/// their game is over.
#[derive(Debug, Default)]
struct Lobby {
    waiting: Vec<Client>,
    sessions: Vec<Session>,
}

impl Lobby {
    fn session_of(&self, player: Uuid) -> Option<usize> {
        self.sessions
            .iter()
            .position(|session| session.clients.iter().any(|client| client.id == player))
    }

    /// Sends out what happened in a game, and drops the game if that ended it.
    fn publish(&mut self, index: usize, events: &[Event]) {
        self.sessions[index].publish(events);
        if self.sessions[index].game.is_over() {
            let session = self.sessions.swap_remove(index);
            log::debug!("Game {} is over", session.id);
        }
    }
}

/// All players and games. The lock is never held while waiting on a client:
/// it is a blocking mutex and nothing here is async.
#[derive(Debug, Default)]
pub(crate) struct ServerState {
    lobby: Mutex<Lobby>,
}

impl ServerState {
    /// Queues a player, and starts a game as soon as enough are waiting.
    pub(crate) fn join(&self, client: Client) {
        let mut lobby = self.lobby();
        log::debug!("Player {} ({}) joined", client.name, client.id);
        lobby.waiting.push(client);
        if lobby.waiting.len() >= NUMBER_PLAYERS_PER_GAME {
            let clients = lobby.waiting.drain(..NUMBER_PLAYERS_PER_GAME).collect();
            lobby.sessions.push(Session::start(clients));
        }
    }

    /// Applies what a player asked for, if the rules allow it right now.
    pub(crate) fn handle_action(&self, player: Uuid, action: &Action) {
        let mut lobby = self.lobby();
        let Some(index) = lobby.session_of(player) else {
            log::debug!("Player {player} is not in a game, ignoring {action:?}");
            return;
        };
        let game = &mut lobby.sessions[index].game;
        let result = match action {
            Action::Roll => {
                let dice = (rand::random_range(1..=6), rand::random_range(1..=6));
                game.roll(player, dice)
            }
            Action::BuyProperty => game.buy(player),
            Action::SkipBuyProperty => game.decline(player),
            #[cfg(debug_assertions)]
            Action::BuyAll => game.debug_take_all_properties(player),
            _ => {
                log::warn!("Player {player} sent {action:?}, which is not a player action");
                return;
            }
        };
        match result {
            Ok(events) => lobby.publish(index, &events),
            Err(error) => log::debug!("Refused {action:?} from player {player}: {error:?}"),
        }
    }

    /// Forgets a player, wherever they are. Must run whenever a connection ends.
    pub(crate) fn disconnect(&self, player: Uuid) {
        let mut lobby = self.lobby();
        lobby.waiting.retain(|client| client.id != player);
        if let Some(index) = lobby.session_of(player) {
            let session = &mut lobby.sessions[index];
            session.clients.retain(|client| client.id != player);
            let events = session.game.leave(player);
            lobby.publish(index, &events);
        }
        log::debug!("Player {player} disconnected");
    }

    /// Number of players waiting and of games running.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        let lobby = self.lobby();
        (lobby.waiting.len(), lobby.sessions.len())
    }

    fn lobby(&self) -> MutexGuard<'_, Lobby> {
        // A panic in one game must not take the other games down with it.
        self.lobby.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
