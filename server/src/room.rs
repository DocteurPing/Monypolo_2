use crate::client::Client;
use shared::protocol::{
    Rejection, RoomPlayer, RoomSnapshot, ServerMessage, PLAYERS_PER_GAME, ROOM_CODE_LENGTH,
};
use uuid::Uuid;

/// What codes are made of. Letters and digits that look alike are left out, and
/// so are vowels, so that a code never spells a word.
const CODE_CHARACTERS: &[u8] = b"BCDFGHJKLMNPQRSTVWXYZ3479";

pub(crate) fn random_code() -> String {
    (0..ROOM_CODE_LENGTH)
        .map(|_| char::from(CODE_CHARACTERS[rand::random_range(0..CODE_CHARACTERS.len())]))
        .collect()
}

/// A private game that has not started yet. It ends with its last player.
#[derive(Debug)]
pub(crate) struct Room {
    code: String,
    /// In the order they came. The first one is the host, so there is always
    /// someone who can start the game.
    clients: Vec<Client>,
}

impl Room {
    pub(crate) fn open(code: String, host: Client) -> Self {
        let room = Self {
            code,
            clients: vec![host],
        };
        room.announce();
        room
    }

    pub(crate) fn code(&self) -> &str {
        &self.code
    }

    pub(crate) fn has(&self, player: Uuid) -> bool {
        self.clients.iter().any(|client| client.id == player)
    }

    pub(crate) fn is_full(&self) -> bool {
        self.clients.len() >= *PLAYERS_PER_GAME.end()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.clients.is_empty()
    }

    pub(crate) fn join(&mut self, client: Client) {
        self.clients.push(client);
        self.announce();
    }

    pub(crate) fn remove(&mut self, is_leaving: impl Fn(&Client) -> bool) {
        let before = self.clients.len();
        self.clients.retain(|client| !is_leaving(client));
        if self.clients.len() < before {
            self.announce();
        }
    }

    /// Whether this player can start the game now.
    pub(crate) fn check_start(&self, player: Uuid) -> Result<(), Rejection> {
        if self.clients.first().map(|host| host.id) != Some(player) {
            return Err(Rejection::NotHost);
        }
        if !PLAYERS_PER_GAME.contains(&self.clients.len()) {
            return Err(Rejection::NotEnoughPlayers);
        }
        Ok(())
    }

    /// The code and the players, for the game that takes the place of the room.
    pub(crate) fn into_parts(self) -> (String, Vec<Client>) {
        (self.code, self.clients)
    }

    fn announce(&self) {
        let players = self.clients.iter().map(|client| RoomPlayer {
            id: client.id,
            name: client.name.clone(),
        });
        let message = ServerMessage::RoomStatus {
            room: RoomSnapshot {
                code: self.code.clone(),
                players: players.collect(),
            },
        };
        for client in &self.clients {
            client.outbox.send(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::protocol::clean_code;

    #[test]
    fn codes_can_be_read_aloud_and_typed_back() {
        for _ in 0..1000 {
            let code = random_code();
            assert_eq!(code.len(), ROOM_CODE_LENGTH);
            assert!(!code.contains(['0', 'O', '1', 'I']), "{code}");
            assert_eq!(clean_code(&code.to_lowercase()), Some(code));
        }
    }
}
