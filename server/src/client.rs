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
