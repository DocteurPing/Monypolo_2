//! Everything the client and the server say to each other.
//!
//! A message is one line of JSON, see [`encode`]. The client sends
//! [`ClientMessage`]s, starting with [`ClientMessage::Hello`], and the server
//! answers with [`ServerMessage`]s.
//!
//! The server owns the game. It always sends the whole [`GameSnapshot`], so
//! clients never have to work out balances, owners or turns themselves.

use crate::board::Tile;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::ops::RangeInclusive;
use uuid::Uuid;

/// Raise this whenever a change here breaks older clients or servers.
pub const PROTOCOL_VERSION: u32 = 1;

pub const PLAYERS_PER_GAME: RangeInclusive<usize> = 2..=6;

pub const MAX_NAME_LENGTH: usize = 20;

/// The server's address, for both sides: `MONYPOLO_ADDRESS`, or a local default.
pub fn server_address() -> String {
    std::env::var("MONYPOLO_ADDRESS").unwrap_or_else(|_| "127.0.0.1:8080".to_owned())
}

/// The name without surrounding spaces, or `None` if it can't be used.
pub fn clean_name(name: &str) -> Option<&str> {
    let name = name.trim();
    let is_valid = !name.is_empty()
        && name.chars().count() <= MAX_NAME_LENGTH
        && !name.chars().any(char::is_control);
    is_valid.then_some(name)
}

/// Turns a message into the line that is sent over the network.
pub fn encode<T: Serialize>(message: &T) -> String {
    let mut line = serde_json::to_string(message).expect("protocol types always serialize");
    line.push('\n');
    line
}

/// Reads back a line made by [`encode`].
pub fn decode<T: DeserializeOwned>(line: &str) -> serde_json::Result<T> {
    serde_json::from_str(line)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Introduces the player. Nothing else is accepted before this.
    Hello {
        protocol: u32,
        name: String,
        /// The token from an earlier [`ServerMessage::Welcome`], to get back
        /// into a running game after losing the connection.
        token: Option<Uuid>,
    },
    /// Waits for a game with this many players in total.
    JoinQueue {
        players: usize,
    },
    LeaveQueue,
    Roll,
    /// Buys the tile that was just offered.
    Buy,
    /// Turns down the tile that was just offered.
    Decline,
    /// Gives up the current game, or declines a rematch.
    LeaveGame,
    /// Asks for another game with the same players, once the game is over.
    Rematch,
    /// Takes every property, to test rent quickly.
    #[cfg(debug_assertions)]
    DebugTakeAllProperties,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Accepts a `Hello`. The player id is public, the token is a secret.
    Welcome { player: Uuid, token: Uuid },
    /// Sent to everyone in a queue whenever it changes.
    QueueStatus { waiting: usize, players: usize },
    /// Answers `LeaveQueue`, unless the game has already started.
    QueueLeft,
    /// The player is now in this game: it started, or they reconnected to it.
    GameJoined { state: GameSnapshot },
    /// What just happened, oldest first, and how the game stands after it.
    GameUpdated {
        events: Vec<GameEvent>,
        state: GameSnapshot,
    },
    /// Answers `LeaveGame`.
    GameLeft,
    /// The game is over, `players` are still around and `ready` of them want a
    /// rematch. There can't be one with fewer than two players.
    RematchStatus { ready: usize, players: usize },
    /// The last message was refused, and nothing changed.
    Rejected { reason: Rejection },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    Malformed,
    /// Client and server have a different [`PROTOCOL_VERSION`].
    IncompatibleVersion,
    /// See [`clean_name`].
    InvalidName,
    HelloExpected,
    AlreadyIdentified,
    /// See [`PLAYERS_PER_GAME`].
    InvalidPlayerCount,
    AlreadyInQueue,
    AlreadyInGame,
    NotInGame,
    NotYourTurn,
    /// The game is waiting for something else.
    NotNow,
    CannotAfford,
    GameOver,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSnapshot {
    /// In turn order. Players who are out stay in the list.
    pub players: Vec<PlayerSnapshot>,
    pub board: Vec<Tile>,
    pub current_player: Uuid,
    pub phase: Phase,
    /// How long until the server plays for the current player.
    pub time_left_ms: u64,
}

impl GameSnapshot {
    pub fn player(&self, id: Uuid) -> Option<&PlayerSnapshot> {
        self.players.iter().find(|player| player.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub id: Uuid,
    pub name: String,
    pub money: u32,
    pub position: usize,
    /// Failed rolls left before release. 0 means the player is not in jail.
    pub jail_turns: u8,
    /// Bankrupt, or left the game.
    pub is_out: bool,
    pub is_connected: bool,
}

/// What a game is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Phase {
    AwaitingRoll,
    AwaitingBuyDecision,
    Over { winner: Uuid },
}

/// Something that happened in a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GameEvent {
    TurnStarted {
        player: Uuid,
    },
    /// The player took too long, so the server plays for them.
    TurnTimedOut {
        player: Uuid,
    },
    DiceRolled {
        player: Uuid,
        dice: (u8, u8),
    },
    Moved {
        player: Uuid,
        position: usize,
    },
    /// The player landed on or passed GO.
    GoMoneyReceived {
        player: Uuid,
        amount: u32,
    },
    /// The game now waits for the player to buy or decline.
    BuyOffered {
        player: Uuid,
        position: usize,
    },
    PropertyBought {
        player: Uuid,
        position: usize,
    },
    BuyDeclined {
        player: Uuid,
        position: usize,
    },
    RentPaid {
        player: Uuid,
        owner: Uuid,
        amount: u32,
    },
    TaxPaid {
        player: Uuid,
        amount: u32,
    },
    SentToJail {
        player: Uuid,
    },
    FreedFromJail {
        player: Uuid,
    },
    /// The player is out. Everything they owned went to `creditor`, or back to
    /// the bank if there is none.
    WentBankrupt {
        player: Uuid,
        creditor: Option<Uuid>,
    },
    /// The player lost their connection, and has some time to come back.
    PlayerDisconnected {
        player: Uuid,
    },
    PlayerReconnected {
        player: Uuid,
    },
    /// The player is gone for good. Everything they owned went back to the bank.
    PlayerLeft {
        player: Uuid,
    },
    GameOver {
        winner: Uuid,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maps::map1::MAP1;

    #[test]
    fn messages_are_readable_json_lines() {
        assert_eq!(encode(&ClientMessage::Roll), "{\"type\":\"roll\"}\n");
        assert_eq!(
            encode(&ClientMessage::JoinQueue { players: 3 }),
            "{\"type\":\"join_queue\",\"players\":3}\n"
        );
        assert_eq!(
            encode(&ServerMessage::Rejected {
                reason: Rejection::NotYourTurn
            }),
            "{\"type\":\"rejected\",\"reason\":\"not_your_turn\"}\n"
        );
    }

    #[test]
    fn a_game_survives_the_trip() {
        let (player, owner) = (Uuid::new_v4(), Uuid::new_v4());
        let mut board = MAP1.clone();
        board[1].set_owner(Some(owner));
        let message = ServerMessage::GameUpdated {
            events: vec![
                GameEvent::DiceRolled {
                    player,
                    dice: (1, 2),
                },
                GameEvent::WentBankrupt {
                    player,
                    creditor: Some(owner),
                },
                GameEvent::GameOver { winner: owner },
            ],
            state: GameSnapshot {
                players: vec![PlayerSnapshot {
                    id: player,
                    name: "Zoë \"Z\"\n".to_owned(),
                    money: 1500,
                    position: 3,
                    jail_turns: 0,
                    is_out: true,
                    is_connected: false,
                }],
                board,
                current_player: player,
                phase: Phase::Over { winner: owner },
                time_left_ms: 1234,
            },
        };
        let line = encode(&message);
        assert_eq!(line.matches('\n').count(), 1, "one message, one line");
        assert_eq!(decode::<ServerMessage>(&line).unwrap(), message);
    }

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(clean_name("  Ann "), Some("Ann"));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name("a\nb"), None);
        assert_eq!(clean_name(&"é".repeat(20)), Some("é".repeat(20).as_str()));
        assert_eq!(clean_name(&"a".repeat(21)), None);
    }
}
