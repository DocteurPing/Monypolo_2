use crate::communication::{handle_connection, serve};
use crate::server_state::ServerState;
use crate::test::chaos_tests::message;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use shared::protocol::{
    decode, encode, ClientMessage, GameEvent, GameSnapshot, Phase, Rejection, ServerMessage,
    PROTOCOL_VERSION,
};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(5);

/// A client on a real connection.
struct TestClient<S> {
    stream: BufReader<S>,
    id: Uuid,
    token: Uuid,
}

impl<S: AsyncRead + AsyncWrite + Unpin> TestClient<S> {
    fn new(stream: S) -> Self {
        TestClient {
            stream: BufReader::new(stream),
            id: Uuid::nil(),
            token: Uuid::nil(),
        }
    }

    async fn hello(&mut self, token: Option<Uuid>) {
        self.send(&hello("Test", token)).await;
        let Some(ServerMessage::Welcome { player, token }) = self.next().await else {
            panic!("not welcome");
        };
        (self.id, self.token) = (player, token);
    }

    async fn write(&mut self, text: &str) {
        let written = self.stream.write_all(text.as_bytes());
        timeout(PATIENCE, written).await.unwrap().unwrap();
    }

    async fn send(&mut self, message: &ClientMessage) {
        self.write(&encode(message)).await;
    }

    /// The next message, or `None` if the server closed the connection.
    async fn next(&mut self) -> Option<ServerMessage> {
        let mut line = String::new();
        let read = timeout(PATIENCE, self.stream.read_line(&mut line));
        match read.await.expect("the server sent nothing") {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(decode(&line).unwrap()),
        }
    }

    /// The next state of the game, skipping everything else.
    async fn next_state(&mut self) -> GameSnapshot {
        loop {
            match self.next().await.expect("the server closed the connection") {
                ServerMessage::GameJoined { state } | ServerMessage::GameUpdated { state, .. } => {
                    return state
                }
                _ => {}
            }
        }
    }

    async fn expect_rejection(&mut self, expected: Rejection) {
        let message = self.next().await;
        assert_eq!(message, Some(ServerMessage::Rejected { reason: expected }));
    }
}

fn hello(name: &str, token: Option<Uuid>) -> ClientMessage {
    ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name: name.to_owned(),
        token,
    }
}

async fn start_server() -> (SocketAddr, Arc<ServerState>) {
    let state = Arc::new(ServerState::default());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, Arc::clone(&state)));
    (address, state)
}

async fn connect(address: SocketAddr) -> TestClient<TcpStream> {
    TestClient::new(TcpStream::connect(address).await.unwrap())
}

/// Two players in a game, the one whose turn it is first.
async fn start_game(address: SocketAddr) -> [TestClient<TcpStream>; 2] {
    let mut a = connect(address).await;
    let mut b = connect(address).await;
    for player in [&mut a, &mut b] {
        player.hello(None).await;
        player.send(&ClientMessage::JoinQueue { players: 2 }).await;
    }
    let state = a.next_state().await;
    b.next_state().await;
    if state.current_player == a.id {
        [a, b]
    } else {
        [b, a]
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
    let [mut current, mut other] = start_game(address).await;
    current.send(&ClientMessage::Roll).await;
    assert_eq!(current.next().await, other.next().await);
}

#[tokio::test]
async fn a_bad_hello_is_explained_and_can_be_retried() {
    let (address, _state) = start_server().await;
    let mut client = connect(address).await;
    client.send(&ClientMessage::Roll).await;
    client.expect_rejection(Rejection::HelloExpected).await;
    client.write("not json\n\n{}\n").await;
    for _ in 0..3 {
        client.expect_rejection(Rejection::Malformed).await;
    }
    client
        .send(&ClientMessage::Hello {
            protocol: PROTOCOL_VERSION + 1,
            name: "Test".to_owned(),
            token: None,
        })
        .await;
    client
        .expect_rejection(Rejection::IncompatibleVersion)
        .await;
    for name in ["", "  ", "a\nb", &"a".repeat(21)] {
        client.send(&hello(name, None)).await;
        client.expect_rejection(Rejection::InvalidName).await;
    }
    client.hello(None).await;
    client.send(&hello("Again", None)).await;
    client.expect_rejection(Rejection::AlreadyIdentified).await;
}

#[tokio::test]
async fn an_endless_line_closes_the_connection() {
    let (address, _state) = start_server().await;
    let mut client = connect(address).await;
    client.write(&"x".repeat(5000)).await;
    assert_eq!(client.next().await, None);
}

#[tokio::test]
async fn a_player_can_come_back_on_a_new_connection() {
    let (address, _state) = start_server().await;
    let [current, mut other] = start_game(address).await;
    let (id, token) = (current.id, current.token);
    drop(current);
    assert!(!other.next_state().await.player(id).unwrap().is_connected);

    let mut current = connect(address).await;
    current.hello(Some(token)).await;
    assert_eq!(current.id, id);
    assert_eq!(current.next_state().await.current_player, id);
    assert!(other.next_state().await.player(id).unwrap().is_connected);
    current.next_state().await;
    current.send(&ClientMessage::Roll).await;
    assert_eq!(current.next().await, other.next().await);
}

#[tokio::test]
async fn the_connection_stays_open_after_the_game() {
    let (address, state) = start_server().await;
    let [mut winner, mut loser] = start_game(address).await;
    loser.send(&ClientMessage::LeaveGame).await;
    let phase = winner.next_state().await.phase;
    assert_eq!(phase, Phase::Over { winner: winner.id });
    assert_eq!(loser.next().await, Some(ServerMessage::GameLeft));
    for player in [&mut winner, &mut loser] {
        player.send(&ClientMessage::JoinQueue { players: 2 }).await;
    }
    winner.next_state().await;
    assert_eq!(state.counts(), (0, 1));
}

#[tokio::test]
async fn a_reset_connection_leaves_the_queue() {
    let (address, state) = start_server().await;
    let mut player = connect(address).await;
    player.hello(None).await;
    player.send(&ClientMessage::JoinQueue { players: 2 }).await;
    wait_for_counts(&state, (1, 0)).await;
    // Makes the server see an error instead of a clean end of stream.
    let socket = player.stream.into_inner();
    socket.set_zero_linger().unwrap();
    drop(socket);
    wait_for_counts(&state, (0, 0)).await;
}

#[tokio::test]
async fn a_message_can_arrive_in_pieces() {
    let (address, _state) = start_server().await;
    let [mut current, mut other] = start_game(address).await;

    // `other` is halfway through a message while the server writes to them.
    let (start, end) = ("{\"type\":\"ro", "ll\"}\n");
    other.write(start).await;
    loop {
        current.send(&ClientMessage::Roll).await;
        // Declining would start an auction.
        current.send(&ClientMessage::Buy).await;
        let mut state = other.next_state().await;
        if state.phase == Phase::AwaitingBuyDecision {
            state = other.next_state().await;
        }
        if state.current_player == other.id {
            break;
        }
    }
    other.write(end).await;
    let Some(ServerMessage::GameUpdated { events, .. }) = other.next().await else {
        panic!("the roll was lost");
    };
    assert!(matches!(events[0], GameEvent::DiceRolled { player, .. } if player == other.id));
}

#[tokio::test]
async fn a_flooding_player_does_not_block_the_others() {
    let (address, _state) = start_server().await;
    let [mut current, _other] = start_game(address).await;
    let flood = encode(&ClientMessage::Decline).repeat(5000);
    // The server may hang up in the middle of it.
    let _ = timeout(PATIENCE, current.stream.write_all(flood.as_bytes())).await;
    start_game(address).await;
}

#[tokio::test]
async fn a_player_who_stops_reading_is_disconnected() {
    // Tiny in-memory pipes, so that the server's writes block immediately.
    let state = Arc::new(ServerState::default());
    let [mut stalled, mut other] = std::array::from_fn(|_| {
        let (client_side, server_side) = tokio::io::duplex(64);
        tokio::spawn(handle_connection(server_side, Arc::clone(&state)));
        TestClient::new(client_side)
    });
    for player in [&mut stalled, &mut other] {
        player.hello(None).await;
        player.send(&ClientMessage::JoinQueue { players: 2 }).await;
    }

    // `stalled` keeps playing but never reads, until the server gives up.
    let game = async {
        loop {
            let state = other.next_state().await;
            if !state.player(stalled.id).unwrap().is_connected {
                return;
            }
            let (player, action) = match state.phase {
                Phase::AwaitingRoll => (state.current_player, ClientMessage::Roll),
                Phase::AwaitingBuyDecision => (state.current_player, ClientMessage::Decline),
                Phase::Auction { passed, .. } => {
                    let has_passed = passed.contains(&other.id);
                    let next = if has_passed { stalled.id } else { other.id };
                    (next, ClientMessage::PassAuction)
                }
                // Nobody ever owns anything here.
                Phase::AwaitingPayment { .. } | Phase::Over { .. } => {
                    panic!("the game went wrong")
                }
            };
            if player == other.id {
                other.send(&action).await;
            } else {
                // Fails once the server hung up, which `other` is told next.
                let _ = stalled.stream.write_all(encode(&action).as_bytes()).await;
            }
        }
    };
    let finished = timeout(PATIENCE * 2, game).await;
    finished.expect("the stalled player was never disconnected");
}

#[tokio::test]
async fn nonsense_never_breaks_the_server() {
    let (address, state) = start_server().await;
    let [mut current, mut other] = start_game(address).await;
    let mut rng = StdRng::seed_from_u64(1);
    for _ in 0..300 {
        let mut client = connect(address).await;
        if rng.random() {
            client.hello(None).await;
        }
        let mut bytes = vec![];
        for _ in 0..20 {
            let message = message(&mut rng, &[current.id, client.id], &[]);
            bytes.extend(encode(&message).into_bytes());
        }
        for _ in 0..rng.random_range(0..20) {
            let place = rng.random_range(0..bytes.len());
            match rng.random_range(0..3) {
                0 => bytes[place] = rng.random(),
                1 => drop(bytes.remove(place)),
                _ => bytes.insert(place, b"\n\"{}[]0"[rng.random_range(0..7)]),
            }
        }
        // The server may close the connection before it has read everything.
        let _ = client.stream.write_all(&bytes).await;
    }
    current.send(&ClientMessage::Roll).await;
    assert_eq!(current.next().await, other.next().await);
    wait_for_counts(&state, (0, 1)).await;
}
