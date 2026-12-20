use crate::client::{Client, Outbox};
use crate::server_state::ServerState;
use shared::protocol::{
    clean_name, decode, ClientMessage, Rejection, ServerMessage, PROTOCOL_VERSION,
};
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// Longest line a client can send. Real messages are much shorter.
const MAX_LINE_BYTES: u64 = 1024;

/// How often the time limits are checked.
const TICK: Duration = Duration::from_millis(250);

/// Runs the server forever.
pub(crate) async fn serve(listener: TcpListener, state: Arc<ServerState>) {
    tokio::join!(
        accept_players(listener, &state),
        enforce_time_limits(&state)
    );
}

async fn accept_players(listener: TcpListener, state: &Arc<ServerState>) {
    loop {
        match listener.accept().await {
            Ok((socket, _)) => {
                tokio::spawn(handle_connection(socket, Arc::clone(state)));
            }
            Err(e) => {
                // For example out of file descriptors: wait for some to free up.
                log::error!("Error accepting a connection: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn enforce_time_limits(state: &ServerState) {
    let mut ticks = tokio::time::interval(TICK);
    loop {
        ticks.tick().await;
        state.tick(Instant::now());
    }
}

/// Serves one client until the connection ends.
pub(crate) async fn handle_connection<S>(socket: S, state: Arc<ServerState>)
where
    S: AsyncRead + AsyncWrite,
{
    let (reader, writer) = tokio::io::split(socket);
    let (outbox, lines) = Outbox::new();

    // Reading and writing run side by side, and neither is restarted when the
    // other makes progress: restarting a read would lose half-received lines.
    tokio::select! {
        result = read_messages(BufReader::new(reader), &outbox, &state) => {
            if let Err(e) = result {
                log::error!("Error reading from a client: {e}");
            }
        }
        result = write_lines(lines, writer) => {
            if let Err(e) = result {
                log::error!("Error writing to a client: {e}");
            }
        }
        () = outbox.closed() => {}
    }
    state.connection_lost(&outbox, Instant::now());
}

/// Handles everything a client sends, until it disconnects.
async fn read_messages<R>(mut reader: R, outbox: &Outbox, state: &ServerState) -> io::Result<()>
where
    R: AsyncBufRead + Unpin,
{
    let mut client: Option<Client> = None;
    while let Some(line) = read_line(&mut reader).await? {
        let message = match decode::<ClientMessage>(&line) {
            Ok(message) => message,
            Err(e) => {
                log::warn!("Received an invalid message ({e}): {line:?}");
                let reason = Rejection::Malformed;
                outbox.send(&ServerMessage::Rejected { reason });
                continue;
            }
        };
        match &client {
            Some(client) => state.handle(client, message, Instant::now()),
            None => match identify(message, outbox, state) {
                Ok(identified) => client = Some(identified),
                Err(reason) => outbox.send(&ServerMessage::Rejected { reason }),
            },
        }
    }
    Ok(())
}

/// Checks a client's first message. They can try again if it is rejected.
fn identify(
    message: ClientMessage,
    outbox: &Outbox,
    state: &ServerState,
) -> Result<Client, Rejection> {
    let ClientMessage::Hello {
        protocol,
        name,
        token,
    } = message
    else {
        return Err(Rejection::HelloExpected);
    };
    if protocol != PROTOCOL_VERSION {
        return Err(Rejection::IncompatibleVersion);
    }
    let name = clean_name(&name).ok_or(Rejection::InvalidName)?;
    Ok(state.hello(name, token, outbox.clone(), Instant::now()))
}

/// The next line, or `None` at the end of the stream.
async fn read_line<R>(reader: &mut R) -> io::Result<Option<String>>
where
    R: AsyncBufRead + Unpin,
{
    let mut line = String::new();
    let length = reader.take(MAX_LINE_BYTES).read_line(&mut line).await?;
    if length as u64 == MAX_LINE_BYTES && !line.ends_with('\n') {
        let error = "the client sent a line that is too long";
        return Err(io::Error::new(io::ErrorKind::InvalidData, error));
    }
    Ok((length > 0).then_some(line))
}

/// Writes queued lines to the client until the connection breaks.
async fn write_lines<W>(mut lines: mpsc::Receiver<String>, mut writer: W) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    while let Some(line) = lines.recv().await {
        writer.write_all(line.as_bytes()).await?;
    }
    Ok(())
}
