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
use std::net::Ipv6Addr;
use std::ops::RangeInclusive;
use uuid::Uuid;

/// Raise this whenever a change here breaks older clients or servers.
pub const PROTOCOL_VERSION: u32 = 5;

pub const PLAYERS_PER_GAME: RangeInclusive<usize> = 2..=6;

pub const MAX_NAME_LENGTH: usize = 20;

/// How many letters and digits the code of a private game has.
pub const ROOM_CODE_LENGTH: usize = 5;

/// What it costs to leave jail early.
pub const JAIL_FINE: u32 = 50;

/// How much higher than the last one a bid has to be. Also the lowest bid.
pub const MIN_RAISE: u32 = 10;

/// How many trades a player can offer during one turn.
pub const TRADES_PER_TURN: u8 = 3;

/// Where the server is, unless a player or `MONYPOLO_ADDRESS` says otherwise.
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:8080";

/// The port of addresses that are written without one.
const DEFAULT_PORT: u16 = 8080;

/// The server's address, for both sides: `MONYPOLO_ADDRESS`, or a local default.
pub fn server_address() -> String {
    address_from_environment().unwrap_or_else(|| DEFAULT_ADDRESS.to_owned())
}

/// The address in `MONYPOLO_ADDRESS`, if there is one.
pub fn address_from_environment() -> Option<String> {
    let address = std::env::var("MONYPOLO_ADDRESS").ok()?;
    // One that can't be right is kept, so that whoever set it sees it again.
    let address = clean_address(&address).unwrap_or(address);
    (!address.trim().is_empty()).then_some(address)
}

/// The address with a port, or `None` if it can't be one. People may leave out
/// the port, and give a name instead of numbers.
pub fn clean_address(address: &str) -> Option<String> {
    let address = address.trim();
    if address.parse::<Ipv6Addr>().is_ok() {
        return Some(format!("[{address}]:{DEFAULT_PORT}"));
    }
    let (host, port) = match address.rsplit_once(':') {
        // The colons inside of brackets belong to the host.
        Some((host, port)) if !port.ends_with(']') => (host, port.parse().ok()?),
        _ => (address, DEFAULT_PORT),
    };
    let ipv6 = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    let is_host = match ipv6 {
        Some(host) => host.parse::<Ipv6Addr>().is_ok(),
        None => {
            !host.is_empty()
                && host
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-._".contains(c))
        }
    };
    is_host.then(|| format!("{host}:{port}"))
}

/// The name without surrounding spaces, or `None` if it can't be used.
pub fn clean_name(name: &str) -> Option<&str> {
    let name = name.trim();
    let is_valid = !name.is_empty()
        && name.chars().count() <= MAX_NAME_LENGTH
        && !name.chars().any(char::is_control);
    is_valid.then_some(name)
}

/// The code of a private game as the server writes it, or `None` if it can't be
/// one. People may type it in lower case.
pub fn clean_code(code: &str) -> Option<String> {
    let code = code.trim();
    let has_length = code.chars().count() == ROOM_CODE_LENGTH;
    has_length.then(|| code.to_ascii_uppercase())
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
    /// Waits for a game with this many players in total, whoever they are.
    JoinQueue {
        players: usize,
    },
    /// Opens a private game. Others can join it with its code.
    CreateRoom,
    /// Joins a private game that has not started yet. See [`clean_code`].
    JoinRoom {
        code: String,
    },
    /// Puts a computer player into an empty seat of the private game. Only the
    /// host can do this.
    AddComputer,
    /// Takes a computer player out of the private game again. Only the host can
    /// do this.
    RemoveComputer {
        player: Uuid,
    },
    /// Starts the private game, with everyone who has joined it. Only the host
    /// can do this.
    StartRoom,
    /// Stops waiting, in the queue or for a private game to start.
    StopWaiting,
    Roll,
    /// Buys the tile that was just offered.
    Buy,
    /// Turns down the tile that was just offered. It is then auctioned.
    Decline,
    /// Pays [`JAIL_FINE`] to leave jail before rolling.
    PayJailFine,
    /// Leaves jail before rolling, with a card that was kept for this.
    UseJailCard,
    /// Builds a house on a tile, or a hotel after the fourth house.
    Build {
        position: usize,
    },
    /// Sells the last house on a tile for half of what it cost.
    SellHouse {
        position: usize,
    },
    Mortgage {
        position: usize,
    },
    LiftMortgage {
        position: usize,
    },
    /// Offers this much in total for the tile that is being auctioned.
    Bid {
        amount: u32,
    },
    /// Stays out of the current auction from now on.
    PassAuction,
    /// Offers a trade to another player. It replaces the one offered before.
    /// Both sides have to give something.
    OfferTrade {
        to: Uuid,
        give: TradeItems,
        take: TradeItems,
    },
    /// Answers the trade with this id, so that it can't be mixed up with one
    /// that was offered in the meantime.
    AnswerTrade {
        id: u32,
        accept: bool,
    },
    WithdrawTrade,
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
    /// Sent to everyone in a private game whenever someone comes or leaves,
    /// until it starts.
    RoomStatus { room: RoomSnapshot },
    /// Answers `StopWaiting`, unless the game has already started.
    WaitingStopped,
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
    /// rematch. There can't be one with fewer than two players. Computer players
    /// are always around and ready.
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
    /// The player is waiting in a private game.
    AlreadyInRoom,
    AlreadyInGame,
    /// No private game has this code.
    NoSuchRoom,
    /// There are as many players as [`PLAYERS_PER_GAME`] allows.
    RoomFull,
    /// The private game is being played, so nobody can join any more.
    RoomStarted,
    NotInRoom,
    /// Only the host can start a private game, and add or remove computer players.
    NotHost,
    /// The computer player to remove is not there.
    NoSuchComputer,
    /// See [`PLAYERS_PER_GAME`].
    NotEnoughPlayers,
    NotInGame,
    NotYourTurn,
    /// The game is waiting for something else.
    NotNow,
    CannotAfford,
    GameOver,
    /// The tile belongs to someone else, or to nobody.
    NotYours,
    /// Not a property, or it already has a hotel.
    CannotBuildHere,
    /// Houses need every tile of the color.
    NeedsFullSet,
    /// Houses in a set can't differ by more than one.
    BuildEvenly,
    NoHouses,
    /// There are houses on the tile or its set.
    HasHouses,
    IsMortgaged,
    NotMortgaged,
    NotInJail,
    NoJailCard,
    /// See [`MIN_RAISE`].
    BidTooLow,
    AlreadyPassed,
    /// One of the players doesn't have what they would give.
    InvalidTrade,
    /// The current player could no longer raise what they owe after the trade.
    TradeLeavesDebt,
    /// See [`TRADES_PER_TURN`].
    TooManyTrades,
    /// The trade was withdrawn, replaced, or is meant for someone else.
    NoSuchTrade,
}

/// A private game that has not started yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSnapshot {
    /// What others have to type to join.
    pub code: String,
    /// In the order they came.
    pub players: Vec<RoomPlayer>,
}

impl RoomSnapshot {
    /// Who can start the game: the first one, not counting computer players. If
    /// they leave, it is whoever came next.
    pub fn host(&self) -> Option<&RoomPlayer> {
        self.players.iter().find(|player| !player.is_computer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPlayer {
    pub id: Uuid,
    pub name: String,
    /// Played by the server.
    pub is_computer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSnapshot {
    /// In turn order. Players who are out stay in the list.
    pub players: Vec<PlayerSnapshot>,
    pub board: Vec<Tile>,
    pub current_player: Uuid,
    pub phase: Phase,
    /// The trade that is waiting for an answer.
    pub trade: Option<Trade>,
    /// How many more the current player can offer during this turn.
    pub trades_left: u8,
    /// How long until the server plays for whoever it is waiting for.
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
    /// Played by the server.
    pub is_computer: bool,
    pub money: u32,
    pub position: usize,
    /// Failed rolls left before release. 0 means the player is not in jail.
    pub jail_turns: u8,
    /// Cards to leave jail with.
    pub jail_cards: u8,
    /// Bankrupt, or left the game.
    pub is_out: bool,
    pub is_connected: bool,
}

/// What a game is waiting for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Phase {
    AwaitingRoll,
    AwaitingBuyDecision,
    /// The current player can't pay this yet. They have to sell houses,
    /// mortgage tiles or trade, and pay as soon as they have enough.
    AwaitingPayment {
        amount: u32,
        /// The bank if there is none.
        creditor: Option<Uuid>,
    },
    /// Everyone can bid on this tile, whoever's turn it is.
    Auction {
        position: usize,
        /// 0 until someone bids.
        bid: u32,
        bidder: Option<Uuid>,
        passed: Vec<Uuid>,
    },
    Over {
        winner: Uuid,
    },
}

/// What one side of a trade hands over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeItems {
    pub money: u32,
    /// Positions on the board.
    pub tiles: Vec<usize>,
    pub jail_cards: u8,
}

impl TradeItems {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trade {
    pub id: u32,
    pub from: Uuid,
    pub to: Uuid,
    /// What `from` hands over.
    pub give: TradeItems,
    /// What `to` hands over.
    pub take: TradeItems,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardDeck {
    Chance,
    CommunityChest,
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
    AuctionStarted {
        position: usize,
    },
    BidPlaced {
        player: Uuid,
        amount: u32,
    },
    AuctionPassed {
        player: Uuid,
    },
    AuctionWon {
        player: Uuid,
        position: usize,
        amount: u32,
    },
    /// Nobody wanted the tile.
    AuctionFailed {
        position: usize,
    },
    /// A house, or a hotel if `houses` is now [`crate::board::HOTEL`].
    HouseBuilt {
        player: Uuid,
        position: usize,
        houses: u8,
        cost: u32,
    },
    /// `houses` are left on the tile.
    HousesSold {
        player: Uuid,
        position: usize,
        houses: u8,
        amount: u32,
    },
    TileMortgaged {
        player: Uuid,
        position: usize,
        amount: u32,
    },
    MortgageLifted {
        player: Uuid,
        position: usize,
        cost: u32,
    },
    TradeOffered {
        trade: Trade,
    },
    TradeDeclined {
        trade: Trade,
    },
    /// The offer ended without an answer: it was taken back, could not be
    /// accepted any more, or the turn went on.
    TradeWithdrawn {
        trade: Trade,
    },
    TradeDone {
        trade: Trade,
    },
    CardDrawn {
        player: Uuid,
        deck: CardDeck,
        text: String,
    },
    /// The bank paid the player because of a card.
    PrizeReceived {
        player: Uuid,
        amount: u32,
    },
    /// The player paid someone because of a card.
    GiftPaid {
        player: Uuid,
        to: Uuid,
        amount: u32,
    },
    /// The player paid the bank, for jail or because of a card.
    FinePaid {
        player: Uuid,
        amount: u32,
    },
    JailCardUsed {
        player: Uuid,
    },
    /// The game now waits for the player to raise money.
    PaymentDue {
        player: Uuid,
        amount: u32,
        creditor: Option<Uuid>,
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
                    is_computer: false,
                    money: 1500,
                    position: 3,
                    jail_turns: 0,
                    jail_cards: 1,
                    is_out: true,
                    is_connected: false,
                }],
                board,
                current_player: player,
                phase: Phase::Over { winner: owner },
                trades_left: 2,
                trade: Some(Trade {
                    id: 7,
                    from: player,
                    to: owner,
                    give: TradeItems::default(),
                    take: TradeItems {
                        money: 50,
                        tiles: vec![1, 3],
                        jail_cards: 1,
                    },
                }),
                time_left_ms: 1234,
            },
        };
        let line = encode(&message);
        assert_eq!(line.matches('\n').count(), 1, "one message, one line");
        assert_eq!(decode::<ServerMessage>(&line).unwrap(), message);
    }

    #[test]
    fn private_games_have_readable_messages_too() {
        assert_eq!(
            encode(&ClientMessage::CreateRoom),
            "{\"type\":\"create_room\"}\n"
        );
        let code = "K7QMX".to_owned();
        assert_eq!(
            encode(&ClientMessage::JoinRoom { code: code.clone() }),
            "{\"type\":\"join_room\",\"code\":\"K7QMX\"}\n"
        );
        let player = |name: &str, is_computer| RoomPlayer {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            is_computer,
        };
        let players = vec![player("Bolt", true), player("Zoë", false)];
        let room = RoomSnapshot { code, players };
        assert_eq!(room.host(), Some(&room.players[1]), "never the computer");
        let message = ServerMessage::RoomStatus { room };
        assert_eq!(decode::<ServerMessage>(&encode(&message)).unwrap(), message);
    }

    #[test]
    fn codes_can_be_typed_in_lower_case() {
        for code in ["K7QMX", "k7qmx", " K7qMx "] {
            assert_eq!(clean_code(code).as_deref(), Some("K7QMX"), "{code:?}");
        }
        // As long as allowed when counted in bytes, but not in letters.
        for code in ["", "K7QM", "K7QMXX", "K7 QMX", "éé7"] {
            assert_eq!(clean_code(code), None, "{code:?}");
        }
    }

    #[test]
    fn addresses_can_leave_out_the_port() {
        for (typed, address) in [
            ("192.168.1.20", "192.168.1.20:8080"),
            (" 192.168.1.20:9000 ", "192.168.1.20:9000"),
            ("my-pc.local", "my-pc.local:8080"),
            ("localhost:81", "localhost:81"),
            ("::1", "[::1]:8080"),
            ("[::1]", "[::1]:8080"),
            ("[fe80::1]:9000", "[fe80::1]:9000"),
        ] {
            let clean = clean_address(typed);
            assert_eq!(clean.as_deref(), Some(address), "{typed:?}");
            assert_eq!(clean_address(address), clean, "{address:?}");
        }
        for typed in [
            "",
            " ",
            ":8080",
            "192.168.1.20:",
            "192.168.1.20:port",
            "192.168.1.20:70000",
            "192.168.1.20 8080",
            "http://192.168.1.20",
            "1:2:3",
            "[::1",
            "[hello]:80",
        ] {
            assert_eq!(clean_address(typed), None, "{typed:?}");
        }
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
