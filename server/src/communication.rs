use crate::server_state::{Client, ServerState};
use crate::wire;
use shared::action::PlayerAction;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Accepts players forever.
pub(crate) async fn serve(listener: TcpListener, state: Arc<ServerState>) {
    loop {
        match listener.accept().await {
            Ok((socket, _)) => {
                tokio::spawn(handle_connection(socket, Arc::clone(&state)));
            }
            Err(e) => {
                // For example out of file descriptors: wait for some to free up.
                log::error!("Error accepting a connection: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Serves one player from their first message until the connection ends.
pub(crate) async fn handle_connection<S>(socket: S, state: Arc<ServerState>)
where
    S: AsyncRead + AsyncWrite,
{
    let (reader, writer) = tokio::io::split(socket);
    let mut lines = BufReader::new(reader).lines();
    let Some(name) = read_name(&mut lines).await else {
        return;
    };

    // `client` is kept here so that its outbox, and with it the connection,
    // stays open after its game is over.
    let (client, messages) = Client::new(name);
    client.send(wire::identify(client.id));
    state.join(client.clone());

    // Reading and writing run side by side, and neither is restarted when the
    // other makes progress: restarting a read would lose half-received lines.
    tokio::select! {
        () = read_actions(&mut lines, &state, client.id) => {}
        () = write_messages(messages, writer) => {}
        () = client.fell_behind() => log::warn!("Player {} reads too slowly", client.id),
    }
    state.disconnect(client.id);
}

/// Reads the player's name from the identify message that opens a connection.
async fn read_name<R>(lines: &mut Lines<R>) -> Option<String>
where
    R: AsyncBufReadExt + Unpin,
{
    let line = match lines.next_line().await {
        Ok(Some(line)) => line,
        Ok(None) => {
            log::debug!("Player disconnected before identifying");
            return None;
        }
        Err(e) => {
            log::error!("Error reading identify message: {e}");
            return None;
        }
    };
    match serde_json::from_str::<PlayerAction>(&line) {
        Ok(PlayerAction {
            data: Some(name), ..
        }) => Some(name),
        Ok(_) => {
            log::error!("Player did not provide a name in identify message");
            None
        }
        Err(e) => {
            log::error!("Invalid identify message ({e}): {line}");
            None
        }
    }
}

/// Applies the player's messages until they disconnect.
async fn read_actions<R>(lines: &mut Lines<R>, state: &ServerState, player: Uuid)
where
    R: AsyncBufReadExt + Unpin,
{
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => match serde_json::from_str::<PlayerAction>(&line) {
                Ok(action) => state.handle_action(player, &action.action_type),
                Err(e) => log::warn!("Player {player} sent an invalid message ({e}): {line}"),
            },
            Ok(None) => return,
            Err(e) => {
                log::error!("Error reading from player {player}: {e}");
                return;
            }
        }
    }
}

/// Writes queued messages to the player until the connection breaks.
async fn write_messages<W>(mut messages: mpsc::Receiver<String>, mut writer: W)
where
    W: AsyncWrite + Unpin,
{
    while let Some(message) = messages.recv().await {
        if let Err(e) = writer.write_all(message.as_bytes()).await {
            log::error!("Error writing to a player: {e}");
            return;
        }
    }
}
