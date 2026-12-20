//! The server as a program, the way players start it.

use shared::protocol::{decode, encode, ClientMessage, ServerMessage, PROTOCOL_VERSION};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};

fn server(address: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_server"));
    command
        .env("MONYPOLO_ADDRESS", address)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Doesn't leave the program running, whatever happens in the test.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_server_says_where_it_is_and_welcomes_players() {
    let mut server = Running(server("127.0.0.1:0").spawn().unwrap());
    let mut output = BufReader::new(server.0.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let address = line.trim().strip_prefix("Server running on ").unwrap();

    let mut connection = TcpStream::connect(address).unwrap();
    let hello = ClientMessage::Hello {
        protocol: PROTOCOL_VERSION,
        name: "Ann".to_owned(),
        token: None,
    };
    connection.write_all(encode(&hello).as_bytes()).unwrap();
    let mut answer = String::new();
    BufReader::new(connection).read_line(&mut answer).unwrap();
    let answer = decode::<ServerMessage>(&answer).unwrap();
    assert!(matches!(answer, ServerMessage::Welcome { .. }));
}

#[test]
fn the_server_explains_why_it_cannot_start() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let output = server(&address).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.starts_with(&format!("Cannot listen on {address}: ")));
}
