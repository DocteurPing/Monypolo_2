use crate::client::{Client, Participant};
use crate::computer;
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

/// A private game that has not started yet. It ends with its last person.
#[derive(Debug)]
pub(crate) struct Room {
    code: String,
    /// In the order they came. The first person is the host, so there is always
    /// someone who can start the game.
    players: Vec<Participant>,
}

impl Room {
    pub(crate) fn open(code: String, host: Client) -> Self {
        let room = Self {
            code,
            players: vec![Participant::Person(host)],
        };
        room.announce();
        room
    }

    pub(crate) fn code(&self) -> &str {
        &self.code
    }

    pub(crate) fn has(&self, player: Uuid) -> bool {
        self.people().any(|client| client.id == player)
    }

    pub(crate) fn is_full(&self) -> bool {
        self.players.len() >= *PLAYERS_PER_GAME.end()
    }

    /// Whether nobody is left to play with the computer players.
    pub(crate) fn is_empty(&self) -> bool {
        self.people().next().is_none()
    }

    pub(crate) fn join(&mut self, client: Client) {
        self.players.push(Participant::Person(client));
        self.announce();
    }

    pub(crate) fn remove(&mut self, is_leaving: impl Fn(&Client) -> bool) {
        let before = self.players.len();
        self.players
            .retain(|player| !player.client().is_some_and(&is_leaving));
        if self.players.len() < before {
            self.announce();
        }
    }

    /// Puts a computer player into an empty seat, if this player is the host.
    pub(crate) fn add_computer(&mut self, host: Uuid) -> Result<(), Rejection> {
        self.check_host(host)?;
        if self.is_full() {
            return Err(Rejection::RoomFull);
        }
        let taken: Vec<_> = self.players.iter().map(Participant::name).collect();
        let computer = Participant::Computer {
            id: Uuid::new_v4(),
            name: computer::free_name(&taken).to_owned(),
        };
        self.players.push(computer);
        self.announce();
        Ok(())
    }

    /// Takes a computer player out again, if `host` is the host.
    pub(crate) fn remove_computer(&mut self, host: Uuid, computer: Uuid) -> Result<(), Rejection> {
        self.check_host(host)?;
        let is_it = |player: &Participant| player.is_computer() && player.id() == computer;
        let seat = self.players.iter().position(is_it);
        self.players.remove(seat.ok_or(Rejection::NoSuchComputer)?);
        self.announce();
        Ok(())
    }

    /// Whether this player can start the game now.
    pub(crate) fn check_start(&self, player: Uuid) -> Result<(), Rejection> {
        self.check_host(player)?;
        if !PLAYERS_PER_GAME.contains(&self.players.len()) {
            return Err(Rejection::NotEnoughPlayers);
        }
        Ok(())
    }

    fn check_host(&self, player: Uuid) -> Result<(), Rejection> {
        let host = self.people().next();
        if host.map(|host| host.id) != Some(player) {
            return Err(Rejection::NotHost);
        }
        Ok(())
    }

    fn people(&self) -> impl Iterator<Item = &Client> {
        self.players.iter().filter_map(Participant::client)
    }

    /// The code and the players, for the game that takes the place of the room.
    pub(crate) fn into_parts(self) -> (String, Vec<Participant>) {
        (self.code, self.players)
    }

    fn announce(&self) {
        let players = self.players.iter().map(|player| RoomPlayer {
            id: player.id(),
            name: player.name().to_owned(),
            is_computer: player.is_computer(),
        });
        let message = ServerMessage::RoomStatus {
            room: RoomSnapshot {
                code: self.code.clone(),
                players: players.collect(),
            },
        };
        for client in self.people() {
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
