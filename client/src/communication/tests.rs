use super::*;
use crate::saved::tests::{saved, TestFolder};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpListener;

const PATIENCE: Duration = Duration::from_secs(10);

/// The server's end of a connection.
struct Connection {
    lines: tokio::io::Lines<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
}

impl Connection {
    async fn accept(listener: &TcpListener) -> Self {
        let accepted = timeout(PATIENCE, listener.accept()).await;
        let (reader, writer) = accepted.unwrap().unwrap().0.into_split();
        let lines = BufReader::new(reader).lines();
        Connection { lines, writer }
    }

    async fn read(&mut self) -> ClientMessage {
        let line = timeout(PATIENCE, self.lines.next_line()).await;
        decode(&line.unwrap().unwrap().unwrap()).unwrap()
    }

    async fn write(&mut self, message: &ServerMessage) {
        let line = encode(message);
        self.writer.write_all(line.as_bytes()).await.unwrap();
    }

    /// Lets the player in, as someone new. Returns their token.
    async fn welcome(&mut self) -> Uuid {
        let (player, token) = (Uuid::new_v4(), Uuid::new_v4());
        self.write(&ServerMessage::Welcome { player, token }).await;
        token
    }

    /// Whether the client has ended the connection.
    async fn is_closed(&mut self) -> bool {
        let line = timeout(PATIENCE, self.lines.next_line()).await;
        !matches!(line.unwrap(), Ok(Some(_)))
    }
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    (listener, address)
}

/// The game's end, without the game.
struct Player {
    events: NetworkReceiver,
    sender: MessageSender,
}

impl Player {
    /// Starts the network without anything to remember.
    fn new() -> Self {
        Player::remembering(SaveFile::open(None))
    }

    fn remembering(file: SaveFile) -> Self {
        let (_, events, sender) = start_network(file, None);
        Player { events, sender }
    }

    fn connect(&mut self, address: &str, name: &str) {
        let (address, name) = (address.to_owned(), name.to_owned());
        self.sender
            .connect(&mut self.events, Login { address, name });
    }

    async fn next(&self) -> NetworkEvent {
        timeout(PATIENCE, self.events.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn assert_welcome(&self) {
        assert!(matches!(self.next().await, NetworkEvent::Connected));
        let event = self.next().await;
        let NetworkEvent::Received(message) = event else {
            panic!("expected a message, got {event:?}");
        };
        assert!(matches!(*message, ServerMessage::Welcome { .. }));
    }

    /// Goes to a new server, which welcomes them.
    async fn on_server() -> (Self, Connection, TcpListener) {
        let (listener, address) = listen().await;
        let mut player = Player::new();
        player.connect(&address, "Ann");
        let mut server = Connection::accept(&listener).await;
        assert_eq!(server.read().await, hello("Ann".to_owned(), None));
        server.welcome().await;
        player.assert_welcome().await;
        (player, server, listener)
    }
}

/// Waits until the file from the last time is free, and returns what is in it.
async fn reopen(folder: &TestFolder) -> SaveFile {
    let is_free = async {
        loop {
            let file = folder.open();
            if *file.saved() != Saved::default() {
                return file;
            }
            drop(file); // That was another one.
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(PATIENCE, is_free).await.unwrap()
}

#[tokio::test]
async fn the_player_is_introduced_again_after_losing_the_connection() {
    let (listener, address) = listen().await;
    let mut player = Player::new();
    player.connect(&address, "Ann");
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), None));
    let token = server.welcome().await;
    player.assert_welcome().await;

    drop(server);
    assert!(matches!(player.next().await, NetworkEvent::Disconnected));
    player.sender.send(ClientMessage::Roll); // Outdated once the connection is back.
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), Some(token)));
    server.welcome().await;
    player.assert_welcome().await;
    player.sender.send(ClientMessage::Buy);
    assert_eq!(server.read().await, ClientMessage::Buy);
}

#[tokio::test]
async fn a_name_given_before_the_server_is_up_is_not_lost() {
    // Takes a free port, and gives it back so that nothing listens on it.
    let (listener, address) = listen().await;
    drop(listener);
    let mut player = Player::new();
    player.connect(&address, "Ann");
    assert!(matches!(player.next().await, NetworkEvent::Disconnected));

    let listener = TcpListener::bind(address).await.unwrap();
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), None));
}

#[tokio::test]
async fn a_refused_name_is_not_sent_again() {
    let (listener, address) = listen().await;
    let mut player = Player::new();
    player.connect(&address, "Bad");
    let mut server = Connection::accept(&listener).await;
    server.read().await;
    let reason = Rejection::InvalidName;
    server.write(&ServerMessage::Rejected { reason }).await;
    let event = player.next().await;
    assert!(matches!(event, NetworkEvent::Refused(r) if r == reason));
    assert!(server.is_closed().await);

    player.connect(&address, "Good");
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Good".to_owned(), None));
}

#[tokio::test]
async fn another_server_replaces_the_current_one() {
    let (mut player, mut old, _listener) = Player::on_server().await;
    let (listener, address) = listen().await;
    player.connect(&address, "Ann");
    assert!(old.is_closed().await);
    let mut new = Connection::accept(&listener).await;
    // The token of the old one is none of its business.
    assert_eq!(new.read().await, hello("Ann".to_owned(), None));
    new.welcome().await;
    player.assert_welcome().await;
}

#[tokio::test]
async fn a_server_that_never_answers_can_be_left_right_away() {
    let (silent, address) = listen().await;
    let mut player = Player::new();
    player.connect(&address, "Ann");
    let mut connection = Connection::accept(&silent).await;
    connection.read().await;

    let (listener, address) = listen().await;
    player.connect(&address, "Ann");
    let accepted = timeout(ANSWER_TIME / 2, Connection::accept(&listener)).await;
    accepted.unwrap().welcome().await;
    player.assert_welcome().await;
}

#[tokio::test]
async fn a_program_that_is_not_the_server_is_no_connection() {
    // One that says something else, and one that says nothing at all.
    for answer in [Some("HTTP/1.1 400 Bad Request\r\n\r\n"), None] {
        let (listener, address) = listen().await;
        let mut player = Player::new();
        player.connect(&address, "Ann");
        let mut other = Connection::accept(&listener).await;
        if let Some(answer) = answer {
            other.writer.write_all(answer.as_bytes()).await.unwrap();
            drop(other);
        }
        let event = player.next().await;
        assert!(matches!(event, NetworkEvent::Disconnected), "{event:?}");
    }
}

#[tokio::test]
async fn a_server_message_can_arrive_in_pieces() {
    let (player, mut server, _listener) = Player::on_server().await;
    let line = encode(&ServerMessage::WaitingStopped);
    let (start, end) = line.split_at(10);
    server.writer.write_all(start.as_bytes()).await.unwrap();
    for _ in 0..3 {
        player.sender.send(ClientMessage::Roll);
        server.read().await;
    }
    server.writer.write_all(end.as_bytes()).await.unwrap();
    assert!(matches!(
        player.next().await,
        NetworkEvent::Received(message) if *message == ServerMessage::WaitingStopped
    ));
}

#[tokio::test]
async fn damaged_messages_are_skipped() {
    let (player, mut server, _listener) = Player::on_server().await;
    let nonsense = "\n{}\n{\"type\":\"from_the_future\"}\nhello\n";
    server.writer.write_all(nonsense.as_bytes()).await.unwrap();
    server.write(&ServerMessage::WaitingStopped).await;
    assert!(matches!(
        player.next().await,
        NetworkEvent::Received(message) if *message == ServerMessage::WaitingStopped
    ));
}

#[tokio::test]
async fn closing_the_game_ends_the_connection() {
    let (player, mut server, listener) = Player::on_server().await;
    drop(player);
    assert!(server.is_closed().await);
    let again = timeout(RETRY_DELAY * 2, listener.accept()).await;
    assert!(again.is_err(), "it doesn't come back");
}

#[tokio::test]
async fn the_last_login_is_remembered_but_not_used_right_away() {
    let (listener, address) = listen().await;
    let folder = TestFolder::new();
    let mut player = Player::remembering(folder.open());
    player.connect(&address, "Ann");
    let mut server = Connection::accept(&listener).await;
    server.read().await;
    server.welcome().await;
    player.assert_welcome().await;
    drop((player, server));

    let file = reopen(&folder).await;
    // The token is of no use without a game.
    assert_eq!(*file.saved(), saved(&address, "Ann", None));
    let (state, events, _sender) = start_network(file, None);
    let login = (state.server.as_str(), state.local_name.as_str());
    assert_eq!(login, (address.as_str(), "Ann"));
    assert!(!state.is_connecting);
    // The player may want to change something first.
    assert!(events.try_recv().is_err());
    let visit = timeout(RETRY_DELAY, listener.accept()).await;
    assert!(visit.is_err());
}

#[tokio::test]
async fn the_address_that_was_set_comes_before_the_last_one() {
    let mut file = SaveFile::open(None);
    let token = Some(Uuid::new_v4());
    file.update(|s| *s = saved("127.0.0.1:1", "Ann", token));
    let (state, ..) = start_network(file, Some("127.0.0.1:2".to_owned()));
    assert_eq!(state.server, "127.0.0.1:2");
    assert_eq!(state.local_name, "Ann");
    assert!(!state.is_connecting, "the game is on another server");
    // Without either, there is a usual one.
    let (state, ..) = start_network(SaveFile::open(None), None);
    assert_eq!(state.server, DEFAULT_ADDRESS);
}

#[tokio::test]
async fn the_token_is_saved_for_as_long_as_there_is_a_game() {
    let (listener, address) = listen().await;
    let folder = TestFolder::new();
    let state = crate::test_client::Client::new().snapshot();
    let mut over = state.clone();
    let winner = over.current_player;
    over.phase = Phase::Over { winner };
    let joined = ServerMessage::GameJoined {
        state: state.clone(),
    };
    let updated = |state| ServerMessage::GameUpdated {
        events: vec![],
        state,
    };
    let ends = [
        (updated(state), true),
        (updated(over), false),
        (ServerMessage::GameLeft, false),
    ];
    for (last_message, is_still_there) in ends {
        let mut player = Player::remembering(folder.open());
        player.connect(&address, "Ann");
        let mut server = Connection::accept(&listener).await;
        server.read().await;
        let token = server.welcome().await;
        server.write(&joined).await;
        server.write(&last_message).await;
        player.assert_welcome().await;
        for _ in 0..2 {
            player.next().await;
        }
        drop((player, server));
        let expected = saved(&address, "Ann", is_still_there.then_some(token));
        let mut file = reopen(&folder).await;
        assert_eq!(*file.saved(), expected, "after {last_message:?}");
        file.update(|saved| *saved = Saved::default());
    }
}

#[tokio::test]
async fn a_saved_token_is_used_until_the_server_knows_better() {
    let (listener, address) = listen().await;
    let folder = TestFolder::new();
    let token = Some(Uuid::new_v4());
    let mut file = folder.open();
    file.update(|s| *s = saved(&address, "Ann", token));
    let (state, events, sender) = start_network(file, None);
    assert!(state.is_connecting);
    let mut player = Player { events, sender };
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), token));
    // Impatient players press the button before there is an answer.
    player.connect(&address, "Anna");
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Anna".to_owned(), token));

    server.welcome().await;
    player.assert_welcome().await;
    drop((player, server));
    let file = reopen(&folder).await;
    assert_eq!(*file.saved(), saved(&address, "Anna", None));
}

#[tokio::test]
async fn a_saved_token_is_forgotten_with_its_server() {
    let (listener, address) = listen().await;
    let folder = TestFolder::new();
    let mut file = folder.open();
    // Nothing listens there.
    file.update(|s| *s = saved("127.0.0.1:1", "Ann", Some(Uuid::new_v4())));
    let mut player = Player::remembering(file);
    assert!(matches!(player.next().await, NetworkEvent::Disconnected));
    player.connect(&address, "Ann");
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), None));
    drop((player, server));
    let file = reopen(&folder).await;
    assert_eq!(*file.saved(), saved(&address, "Ann", None));
}
