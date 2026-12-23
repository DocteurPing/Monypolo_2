use shared::protocol::{encode, ServerMessage};
use std::sync::Arc;
use tokio::sync::{mpsc, Notify};
use uuid::Uuid;

/// Messages a client can be behind by before it is disconnected.
const OUTBOX_CAPACITY: usize = 64;

/// One connection, seen from the rest of the server: a way to write to it and
/// to close it.
#[derive(Debug, Clone)]
pub(crate) struct Outbox {
    lines: mpsc::Sender<String>,
    closing: Arc<Notify>,
}

impl Outbox {
    /// Returns the outbox and the lines to write to the socket.
    pub(crate) fn new() -> (Self, mpsc::Receiver<String>) {
        let (lines, to_write) = mpsc::channel(OUTBOX_CAPACITY);
        let closing = Arc::new(Notify::new());
        (Self { lines, closing }, to_write)
    }

    pub(crate) fn send(&self, message: &ServerMessage) {
        self.send_line(encode(message));
    }

    /// Queues a line without ever waiting, so that a client that stopped
    /// reading can't hold up the others. Such a client is disconnected instead.
    pub(crate) fn send_line(&self, line: String) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.lines.try_send(line) {
            log::warn!("A client reads too slowly, disconnecting it");
            self.close();
        }
    }

    pub(crate) fn close(&self) {
        self.closing.notify_one();
    }

    /// Resolves once [`Outbox::close`] was called.
    pub(crate) async fn closed(&self) {
        self.closing.notified().await;
    }

    pub(crate) fn is_same_connection(&self, other: &Outbox) -> bool {
        Arc::ptr_eq(&self.closing, &other.closing)
    }
}

/// A player who said hello.
#[derive(Debug, Clone)]
pub(crate) struct Client {
    /// Known to everyone.
    pub(crate) id: Uuid,
    /// Known only to this player, who can use it to reconnect.
    pub(crate) token: Uuid,
    pub(crate) name: String,
    pub(crate) outbox: Outbox,
}

/// Someone who has a seat in a game.
#[derive(Debug, Clone)]
pub(crate) enum Participant {
    Person(Client),
    /// The server plays for them, see [`crate::computer`].
    Computer {
        id: Uuid,
        name: String,
    },
}

impl Participant {
    pub(crate) fn id(&self) -> Uuid {
        match self {
            Participant::Person(client) => client.id,
            Participant::Computer { id, .. } => *id,
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Participant::Person(client) => &client.name,
            Participant::Computer { name, .. } => name,
        }
    }

    pub(crate) fn is_computer(&self) -> bool {
        self.client().is_none()
    }

    /// `None` for computer players.
    pub(crate) fn client(&self) -> Option<&Client> {
        match self {
            Participant::Person(client) => Some(client),
            Participant::Computer { .. } => None,
        }
    }
}
