use crate::game_state::{handle_network_event, GameUi, GamesState};
use async_channel::{unbounded, Receiver, Sender};
use bevy::prelude::{Deref, Res, ResMut, Resource};
use shared::protocol::{decode, encode, ClientMessage, ServerMessage, PROTOCOL_VERSION};
use std::io;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use uuid::Uuid;

const RETRY_DELAY: Duration = Duration::from_secs(1);

/// What the network task tells the game.
#[derive(Debug)]
pub(crate) enum NetworkEvent {
    Connected,
    /// Also sent every time a new attempt to connect fails.
    Disconnected,
    Received(Box<ServerMessage>),
}

#[derive(Resource, Deref)]
pub(crate) struct NetworkReceiver(pub(crate) Receiver<NetworkEvent>);

#[derive(Resource, Clone)]
pub(crate) struct MessageSender(pub(crate) Sender<ClientMessage>);

impl MessageSender {
    /// Sends a message to the server. It is dropped if there is no connection.
    pub(crate) fn send(&self, message: ClientMessage) {
        log::debug!("Sending {message:?}");
        // The channel is unbounded, so this only fails once the task is gone.
        if let Err(e) = self.0.try_send(message) {
            log::error!("The network task has stopped: {e}");
        }
    }

    /// Introduces the player to the server. Works offline too: they are then
    /// introduced as soon as there is a connection.
    pub(crate) fn send_name(&self, name: String) {
        self.send(hello(name, None));
    }
}

fn hello(name: String, token: Option<Uuid>) -> ClientMessage {
    ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name,
        token,
    }
}

/// Starts the task that talks to the server, for as long as the game runs.
pub(crate) fn start_network(address: String) -> (NetworkReceiver, MessageSender) {
    let (to_game, from_network) = unbounded();
    let (to_network, from_game) = unbounded();
    tokio::spawn(stay_connected(address, to_game, from_game));
    (NetworkReceiver(from_network), MessageSender(to_network))
}

/// Who the player is, to get back into their game on a new connection.
struct Identity {
    name: String,
    token: Option<Uuid>,
}

async fn stay_connected(
    address: String,
    to_game: Sender<NetworkEvent>,
    from_game: Receiver<ClientMessage>,
) {
    let mut identity = None;
    while !from_game.is_closed() {
        let result = match TcpStream::connect(&address).await {
            Ok(stream) => talk(stream, &to_game, &from_game, &mut identity).await,
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            log::warn!("No connection to {address}: {e}");
        }
        let _ = to_game.send(NetworkEvent::Disconnected).await;
        tokio::time::sleep(RETRY_DELAY).await;
    }
}

/// Passes messages back and forth until the connection or the game ends.
async fn talk(
    stream: TcpStream,
    to_game: &Sender<NetworkEvent>,
    from_game: &Receiver<ClientMessage>,
    identity: &mut Option<Identity>,
) -> io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    // What was asked while offline is outdated by now, except for a name.
    while let Ok(message) = from_game.try_recv() {
        if let ClientMessage::Hello { name, token, .. } = message {
            *identity = Some(Identity { name, token });
        }
    }
    let _ = to_game.send(NetworkEvent::Connected).await;
    if let Some(Identity { name, token }) = identity {
        let hello = hello(name.clone(), *token);
        writer.write_all(encode(&hello).as_bytes()).await?;
    }

    loop {
        tokio::select! {
            line = lines.next_line() => {
                let line = line?.ok_or(io::ErrorKind::UnexpectedEof)?;
                let message = match decode::<ServerMessage>(&line) {
                    Ok(message) => message,
                    Err(e) => {
                        log::error!("Received an invalid message ({e}): {line}");
                        continue;
                    }
                };
                match (&message, &mut *identity) {
                    (ServerMessage::Welcome { token, .. }, Some(identity)) => {
                        identity.token = Some(*token);
                    }
                    // The name was refused, so don't introduce them with it again.
                    (ServerMessage::Rejected { .. }, Some(Identity { token: None, .. })) => {
                        *identity = None;
                    }
                    _ => {}
                }
                let _ = to_game.send(NetworkEvent::Received(Box::new(message))).await;
            }
            message = from_game.recv() => {
                let Ok(message) = message else {
                    return Ok(()); // The game was closed.
                };
                if let ClientMessage::Hello { name, token, .. } = &message {
                    *identity = Some(Identity { name: name.clone(), token: *token });
                }
                writer.write_all(encode(&message).as_bytes()).await?;
            }
        }
    }
}

pub(crate) fn receive_messages(
    receiver: Res<NetworkReceiver>,
    mut state: ResMut<GamesState>,
    mut ui: GameUi,
) {
    while let Ok(event) = receiver.try_recv() {
        handle_network_event(event, &mut state, &mut ui);
    }
}

#[cfg(test)]
mod tests;
