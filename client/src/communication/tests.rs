use super::*;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpListener;
use tokio::time::timeout;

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
}

async fn next(events: &NetworkReceiver) -> NetworkEvent {
    timeout(PATIENCE, events.recv()).await.unwrap().unwrap()
}

#[tokio::test]
async fn the_player_is_introduced_again_after_losing_the_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (events, sender) = start_network(address);

    let mut server = Connection::accept(&listener).await;
    assert!(matches!(next(&events).await, NetworkEvent::Connected));
    sender.send_name("Ann".to_owned());
    assert_eq!(server.read().await, hello("Ann".to_owned(), None));
    let (player, token) = (Uuid::new_v4(), Uuid::new_v4());
    server
        .write(&ServerMessage::Welcome { player, token })
        .await;
    assert!(matches!(
        next(&events).await,
        NetworkEvent::Received(message) if matches!(*message, ServerMessage::Welcome { .. })
    ));

    drop(server);
    assert!(matches!(next(&events).await, NetworkEvent::Disconnected));
    sender.send(ClientMessage::Roll); // Outdated once the connection is back.
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), Some(token)));
    assert!(matches!(next(&events).await, NetworkEvent::Connected));
    sender.send(ClientMessage::Buy);
    assert_eq!(server.read().await, ClientMessage::Buy);
}

#[tokio::test]
async fn a_name_given_before_the_server_is_up_is_not_lost() {
    // Takes a free port, and gives it back so that nothing listens on it.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let (events, sender) = start_network(address.to_string());
    assert!(matches!(next(&events).await, NetworkEvent::Disconnected));
    sender.send_name("Ann".to_owned());

    let listener = TcpListener::bind(address).await.unwrap();
    let mut server = Connection::accept(&listener).await;
    assert_eq!(server.read().await, hello("Ann".to_owned(), None));
}

#[tokio::test]
async fn a_refused_name_is_not_sent_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (events, sender) = start_network(listener.local_addr().unwrap().to_string());
    let mut server = Connection::accept(&listener).await;
    sender.send_name("Bad".to_owned());
    server.read().await;
    let reason = shared::protocol::Rejection::InvalidName;
    server.write(&ServerMessage::Rejected { reason }).await;
    while !matches!(next(&events).await, NetworkEvent::Received(_)) {}

    drop(server);
    let mut server = Connection::accept(&listener).await;
    sender.send_name("Good".to_owned());
    assert_eq!(server.read().await, hello("Good".to_owned(), None));
}

#[tokio::test]
async fn a_server_message_can_arrive_in_pieces() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (events, sender) = start_network(listener.local_addr().unwrap().to_string());
    let mut server = Connection::accept(&listener).await;
    next(&events).await;
    let line = encode(&ServerMessage::WaitingStopped);
    let (start, end) = line.split_at(10);
    server.writer.write_all(start.as_bytes()).await.unwrap();
    for _ in 0..3 {
        sender.send(ClientMessage::Roll);
        server.read().await;
    }
    server.writer.write_all(end.as_bytes()).await.unwrap();
    assert!(matches!(
        next(&events).await,
        NetworkEvent::Received(message) if *message == ServerMessage::WaitingStopped
    ));
}

#[tokio::test]
async fn damaged_messages_are_skipped() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (events, _sender) = start_network(listener.local_addr().unwrap().to_string());
    let mut server = Connection::accept(&listener).await;
    next(&events).await;
    let nonsense = "\n{}\n{\"type\":\"from_the_future\"}\nhello\n";
    server.writer.write_all(nonsense.as_bytes()).await.unwrap();
    server.write(&ServerMessage::WaitingStopped).await;
    assert!(matches!(
        next(&events).await,
        NetworkEvent::Received(message) if *message == ServerMessage::WaitingStopped
    ));
}

#[tokio::test]
async fn closing_the_game_ends_the_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (events, sender) = start_network(listener.local_addr().unwrap().to_string());
    let mut server = Connection::accept(&listener).await;
    next(&events).await;
    drop((events, sender));
    let line = timeout(PATIENCE, server.lines.next_line()).await;
    assert_eq!(line.unwrap().unwrap(), None);
    let again = timeout(RETRY_DELAY * 2, listener.accept()).await;
    assert!(again.is_err(), "it doesn't come back");
}
