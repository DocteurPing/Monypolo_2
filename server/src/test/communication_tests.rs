use crate::communication::{handle_connection, serve};
use crate::server_state::ServerState;
use shared::action::PlayerAction;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(5);

/// A player talking to the server the way the real client does.
struct TestPlayer<S> {
    stream: BufReader<S>,
    id: String,
}

impl<S: AsyncRead + AsyncWrite + Unpin> TestPlayer<S> {
    async fn identify(stream: S) -> Self {
        let mut player = TestPlayer {
            stream: BufReader::new(stream),
            id: String::new(),
        };
        player
            .write(r#"{"action_type":"Identify","data":"Test"}"#)
            .await;
        player.write("\n").await;
        player.id = player.wait_for("Identify").await;
        player
    }

    async fn write(&mut self, text: &str) {
        let written = self.stream.write_all(text.as_bytes());
        timeout(PATIENCE, written).await.unwrap().unwrap();
    }

    async fn send(&mut self, action: &str) {
        self.write(&format!("{{\"action_type\":\"{action}\",\"data\":null}}\n"))
            .await;
    }

    /// The next message, or `None` if the server closed the connection.
    async fn next(&mut self) -> Option<PlayerAction> {
        let mut line = String::new();
        let read = timeout(PATIENCE, self.stream.read_line(&mut line));
        match read.await.expect("the server sent nothing") {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&line).unwrap()),
        }
    }

    /// Skips to the next message of this type and returns its data.
    async fn wait_for(&mut self, action: &str) -> String {
        loop {
            let message = self.next().await.expect("the server closed the connection");
            if format!("{:?}", message.action_type) == action {
                return message.data.unwrap_or_default();
            }
        }
    }
}

async fn start_server() -> (std::net::SocketAddr, Arc<ServerState>) {
    let state = Arc::new(ServerState::default());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, Arc::clone(&state)));
    (address, state)
}

async fn connect(address: std::net::SocketAddr) -> TestPlayer<TcpStream> {
    TestPlayer::identify(TcpStream::connect(address).await.unwrap()).await
}

/// Two players in a game, the one whose turn it is first.
async fn start_game(
    address: std::net::SocketAddr,
) -> (TestPlayer<TcpStream>, TestPlayer<TcpStream>) {
    let mut a = connect(address).await;
    let mut b = connect(address).await;
    let turn = a.wait_for("PlayerTurn").await;
    b.wait_for("PlayerTurn").await;
    if turn == a.id {
        (a, b)
    } else {
        (b, a)
    }
}

async fn wait_for_counts(state: &ServerState, counts: (usize, usize)) {
    let reached = async {
        while state.counts() != counts {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    if timeout(PATIENCE, reached).await.is_err() {
        panic!("expected {counts:?}, got {:?}", state.counts());
    }
}

#[tokio::test]
async fn two_players_can_play() {
    let (address, _state) = start_server().await;
    let (mut current, mut other) = start_game(address).await;
    current.send("Roll").await;
    current.wait_for("Roll").await;
    other.wait_for("Roll").await;
}

#[tokio::test]
async fn the_other_player_wins_when_one_disconnects() {
    let (address, state) = start_server().await;
    let (current, mut other) = start_game(address).await;
    drop(current);
    assert_eq!(other.wait_for("GameOver").await, other.id);

    let (mut current, other) = start_game(address).await;
    drop(other);
    assert_eq!(current.wait_for("GameOver").await, current.id);
    assert_eq!(state.counts(), (0, 0));
}

#[tokio::test]
async fn the_connection_stays_open_after_the_game() {
    let (address, _state) = start_server().await;
    let (mut winner, loser) = start_game(address).await;
    drop(loser);
    winner.wait_for("GameOver").await;
    let closed = timeout(Duration::from_millis(100), winner.stream.fill_buf()).await;
    assert!(closed.is_err(), "the server hung up on the winner");
}

#[tokio::test]
async fn a_reset_connection_leaves_the_queue() {
    let (address, state) = start_server().await;
    let player = connect(address).await;
    wait_for_counts(&state, (1, 0)).await;
    // Closing with unread data or zero linger makes the server see an error
    // instead of a clean end of stream.
    let socket = player.stream.into_inner();
    socket.set_zero_linger().unwrap();
    drop(socket);
    wait_for_counts(&state, (0, 0)).await;
}

#[tokio::test]
async fn a_message_can_arrive_in_pieces() {
    let (address, _state) = start_server().await;
    let (mut current, mut other) = start_game(address).await;

    // `other` is halfway through a message while the server writes to them.
    other.write(r#"{"action_type":"Ro"#).await;
    let mut turn = current.id.clone();
    while turn != other.id {
        current.send("Roll").await;
        current.send("SkipBuyProperty").await;
        turn = other.wait_for("PlayerTurn").await;
    }
    other.write("ll\",\"data\":null}\n").await;
    other.wait_for("Roll").await;
}

#[tokio::test]
async fn invalid_messages_are_ignored() {
    let (address, _state) = start_server().await;
    let (mut current, _other) = start_game(address).await;
    current.write("not json\n\n{}\n").await;
    current.send("Roll").await;
    current.wait_for("Roll").await;
}

#[tokio::test]
async fn a_flooding_player_does_not_block_the_others() {
    let (address, _state) = start_server().await;
    let (mut current, other) = start_game(address).await;
    drop(other);
    let flood = "{\"action_type\":\"SkipBuyProperty\",\"data\":null}\n".repeat(5000);
    current.write(&flood).await;
    start_game(address).await;
}

/// Connects through a tiny in-memory pipe, so that a player who stops reading
/// blocks the server's writes almost immediately.
async fn connect_with_small_buffer(state: &Arc<ServerState>) -> TestPlayer<DuplexStream> {
    let (client_side, server_side) = tokio::io::duplex(64);
    tokio::spawn(handle_connection(server_side, Arc::clone(state)));
    TestPlayer::identify(client_side).await
}

#[tokio::test]
async fn a_player_who_stops_reading_is_disconnected() {
    let state = Arc::new(ServerState::default());
    let mut stalled = connect_with_small_buffer(&state).await;
    let other = connect_with_small_buffer(&state).await;
    wait_for_counts(&state, (0, 1)).await;

    // `stalled` keeps playing but never reads, until the server gives up.
    let (mut other_reader, mut other_writer) = tokio::io::split(other.stream.into_inner());
    let game_over = async {
        let mut lines = BufReader::new(&mut other_reader).lines();
        while let Some(line) = lines.next_line().await.unwrap() {
            if line.contains("GameOver") {
                return line.contains(&other.id);
            }
        }
        false
    };
    let play = async {
        loop {
            for action in ["Roll", "SkipBuyProperty"] {
                let line = format!("{{\"action_type\":\"{action}\",\"data\":null}}\n");
                let _ = stalled.stream.write_all(line.as_bytes()).await;
                let _ = other_writer.write_all(line.as_bytes()).await;
            }
            tokio::task::yield_now().await;
        }
    };
    let won = timeout(PATIENCE * 2, async {
        tokio::select! {
            won = game_over => won,
            () = play => unreachable!(),
        }
    });
    assert!(won.await.expect("the stalled player blocked the game"));
    assert_eq!(state.counts(), (0, 0));
}
