use crate::game_state::{handle_network_event, GameUi, GamesState};
use crate::saved::{SaveFile, Saved};
use async_channel::{unbounded, Receiver, Sender};
use bevy::prelude::{Deref, Res, ResMut, Resource};
use shared::protocol::{
    decode, encode, ClientMessage, Phase, Rejection, ServerMessage, DEFAULT_ADDRESS,
    PROTOCOL_VERSION,
};
use std::io;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

const RETRY_DELAY: Duration = Duration::from_secs(1);

/// How long a server can take to accept a connection, and then to answer. Some
/// addresses never do either, and the player wants to know that.
const ANSWER_TIME: Duration = Duration::from_secs(5);

/// What the network task tells the game.
#[derive(Debug)]
pub(crate) enum NetworkEvent {
    /// The server has welcomed the player. What it said comes next.
    Connected,
    /// Also sent every time a new attempt to connect fails.
    Disconnected,
    /// The server doesn't let the player in, so there are no more attempts.
    Refused(Rejection),
    Received(Box<ServerMessage>),
}

/// Who the player is, and which server they play on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Login {
    pub(crate) address: String,
    pub(crate) name: String,
}

/// Tells the network task to go to a server.
pub(crate) struct Visit {
    pub(crate) login: Login,
    pub(crate) to_game: Sender<NetworkEvent>,
}

/// What happens on the server that the player chose last.
#[derive(Resource, Deref)]
pub(crate) struct NetworkReceiver(Receiver<NetworkEvent>);

#[derive(Resource, Clone)]
pub(crate) struct MessageSender {
    messages: Sender<ClientMessage>,
    visits: Sender<Visit>,
}

/// The ends of the channels that [`NetworkReceiver`] and [`MessageSender`] don't
/// have.
pub(crate) struct NetworkEnd {
    pub(crate) messages: Receiver<ClientMessage>,
    pub(crate) visits: Receiver<Visit>,
}

/// Connects the game with whatever plays the role of the network.
pub(crate) fn channels() -> (NetworkReceiver, MessageSender, NetworkEnd) {
    let (to_messages, messages) = unbounded();
    let (to_visits, visits) = unbounded();
    let sender = MessageSender {
        messages: to_messages,
        visits: to_visits,
    };
    // Nothing happens before the first visit.
    let receiver = NetworkReceiver(unbounded().1);
    (receiver, sender, NetworkEnd { messages, visits })
}

impl MessageSender {
    /// Sends a message to the server. It is dropped if there is no connection.
    pub(crate) fn send(&self, message: ClientMessage) {
        log::debug!("Sending {message:?}");
        // The channel is unbounded, so this only fails once the task is gone.
        if let Err(e) = self.messages.try_send(message) {
            log::error!("The network task has stopped: {e}");
        }
    }

    /// Leaves the server that the player is on, and keeps trying to get them
    /// into this one.
    pub(crate) fn connect(&self, receiver: &mut NetworkReceiver, login: Login) {
        // With a new channel, nothing from the last server gets mixed up with
        // what comes from this one.
        let (to_game, from_network) = unbounded();
        receiver.0 = from_network;
        if let Err(e) = self.visits.try_send(Visit { login, to_game }) {
            log::error!("The network task has stopped: {e}");
        }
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
///
/// It waits until the player has chosen a server, unless they were in a game
/// when they closed the client: then it goes right back there. `address` is used
/// instead of the one from the last time.
pub(crate) fn start_network(
    file: SaveFile,
    address: Option<String>,
) -> (GamesState, NetworkReceiver, MessageSender) {
    let Saved {
        address: last_address,
        name,
        token,
    } = file.saved().clone();
    let address = address.unwrap_or_else(|| match last_address.as_str() {
        "" => DEFAULT_ADDRESS.to_owned(),
        address => address.to_owned(),
    });
    let is_rejoining = token.is_some() && address == last_address;
    let login = Login { address, name };
    let state = GamesState::before_login(login.clone(), is_rejoining);

    let (mut receiver, sender, NetworkEnd { messages, visits }) = channels();
    if is_rejoining {
        sender.connect(&mut receiver, login);
    }
    tokio::spawn(visit_servers(file, visits, messages));
    (state, receiver, sender)
}

/// Goes from one server to the next, until the game is closed.
async fn visit_servers(
    mut file: SaveFile,
    visits: Receiver<Visit>,
    messages: Receiver<ClientMessage>,
) {
    let mut next = visits.recv().await;
    while let Ok(visit) = next {
        next = tokio::select! {
            // This also ends the connection to the current one.
            next = visits.recv() => next,
            () = stay_connected(visit, &messages, &mut file) => visits.recv().await,
        };
    }
}

/// Talks to one server, and comes back to it whenever the connection is lost.
/// Only returns if the server doesn't want the player.
async fn stay_connected(
    Visit { login, to_game }: Visit,
    messages: &Receiver<ClientMessage>,
    file: &mut SaveFile,
) {
    let Login { address, name } = login;
    // A token is a secret between the player and the server that made it.
    let is_same_server = file.saved().address == address;
    let mut token = file.saved().token.filter(|_| is_same_server);
    file.update(|saved| {
        *saved = Saved {
            address: address.clone(),
            name: name.clone(),
            token,
        }
    });
    loop {
        let hello = hello(name.clone(), token);
        match talk(&address, hello, &mut token, &to_game, messages, file).await {
            Ok(reason) => {
                let _ = to_game.send(NetworkEvent::Refused(reason)).await;
                return;
            }
            Err(e) => log::warn!("No connection to {address}: {e}"),
        }
        let _ = to_game.send(NetworkEvent::Disconnected).await;
        sleep(RETRY_DELAY).await;
    }
}

/// Passes messages back and forth until the connection ends. Returns why the
/// server refuses the player, if it does.
async fn talk(
    address: &str,
    hello: ClientMessage,
    token: &mut Option<Uuid>,
    to_game: &Sender<NetworkEvent>,
    messages: &Receiver<ClientMessage>,
    file: &mut SaveFile,
) -> io::Result<Rejection> {
    let stream = timeout(ANSWER_TIME, TcpStream::connect(address)).await??;
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let too_late = sleep(ANSWER_TIME);
    tokio::pin!(too_late);

    // What was asked while offline is outdated by now.
    while messages.try_recv().is_ok() {}
    writer.write_all(encode(&hello).as_bytes()).await?;
    // Any program could listen there. Only the server welcomes players.
    let mut is_welcome = false;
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
                match &message {
                    ServerMessage::Welcome { token: new, .. } => {
                        *token = Some(*new);
                        is_welcome = true;
                        let _ = to_game.send(NetworkEvent::Connected).await;
                    }
                    ServerMessage::Rejected { reason } if !is_welcome => return Ok(*reason),
                    _ => {}
                }
                remember_game(&message, *token, file);
                let _ = to_game.send(NetworkEvent::Received(Box::new(message))).await;
            }
            message = messages.recv() => {
                let message = message.map_err(io::Error::other)?;
                writer.write_all(encode(&message).as_bytes()).await?;
            }
            () = &mut too_late, if !is_welcome => return Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

/// Keeps the token in the file for as long as it leads back into a game.
fn remember_game(message: &ServerMessage, token: Option<Uuid>, file: &mut SaveFile) {
    let token = match message {
        ServerMessage::GameJoined { .. } => token,
        // It is a new one if the server has nothing to come back to.
        ServerMessage::Welcome { .. } => token.filter(|_| file.saved().token == token),
        ServerMessage::GameLeft => None,
        ServerMessage::GameUpdated { state, .. } if matches!(state.phase, Phase::Over { .. }) => {
            None
        }
        _ => return,
    };
    file.update(|saved| saved.token = token);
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
