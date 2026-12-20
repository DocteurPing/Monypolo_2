//! The rules of the game, with no networking and no randomness.
//!
//! The caller passes in the dice and gets back the [`GameEvent`]s that resulted,
//! in order. The same calls always give the same game, so every rule can be
//! tested with exact rolls.

use shared::board::{PropertyLevel, Tile};
use shared::protocol::{GameEvent, Phase, Rejection};
use uuid::Uuid;

const STARTING_MONEY: u32 = 1500;
/// Failed rolls after which a jailed player is released.
const JAIL_TURNS: u8 = 3;
/// Doubles in a row that send a player to jail.
const DOUBLES_LIMIT: u8 = 3;

#[derive(Debug)]
pub(crate) struct Player {
    pub(crate) id: Uuid,
    pub(crate) money: u32,
    pub(crate) position: usize,
    /// Failed rolls left before release. 0 means the player is not in jail.
    pub(crate) jail_turns: u8,
    /// Bankrupt, or left the game. The seat is kept so turn order never shifts.
    pub(crate) is_out: bool,
}

#[derive(Debug)]
pub(crate) struct Game {
    players: Vec<Player>,
    board: Vec<Tile>,
    /// Index in `players` of whoever's turn it is.
    turn: usize,
    phase: Phase,
    doubles_in_a_row: u8,
    /// The current player rolled a double and plays again.
    rolls_again: bool,
}

impl Game {
    /// Starts a game where `player_ids[first]` plays first.
    pub(crate) fn new(player_ids: &[Uuid], board: Vec<Tile>, first: usize) -> Self {
        debug_assert!(first < player_ids.len());
        Self {
            players: player_ids
                .iter()
                .map(|&id| Player {
                    id,
                    money: STARTING_MONEY,
                    position: 0,
                    jail_turns: 0,
                    is_out: false,
                })
                .collect(),
            board,
            turn: first,
            phase: Phase::AwaitingRoll,
            doubles_in_a_row: 0,
            rolls_again: false,
        }
    }

    pub(crate) fn current_player(&self) -> Uuid {
        self.current().id
    }

    /// In turn order.
    pub(crate) fn players(&self) -> &[Player] {
        &self.players
    }

    pub(crate) fn board(&self) -> &[Tile] {
        &self.board
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Over { .. })
    }

    /// Plays the current player's roll, up to the next decision or turn.
    pub(crate) fn roll(
        &mut self,
        player: Uuid,
        dice: (u8, u8),
    ) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, Phase::AwaitingRoll)?;
        let mut events = vec![GameEvent::DiceRolled { player, dice }];
        let is_double = dice.0 == dice.1;

        if self.current().jail_turns > 0 {
            if !is_double {
                self.current_mut().jail_turns -= 1;
                if self.current().jail_turns == 0 {
                    events.push(GameEvent::FreedFromJail { player });
                }
                self.end_turn(&mut events);
                return Ok(events);
            }
            // Leaving jail on a double moves the player but gives no extra turn.
            self.current_mut().jail_turns = 0;
            events.push(GameEvent::FreedFromJail { player });
        } else if is_double {
            self.doubles_in_a_row += 1;
            if self.doubles_in_a_row == DOUBLES_LIMIT {
                self.send_to_jail(&mut events);
                self.end_turn(&mut events);
                return Ok(events);
            }
            self.rolls_again = true;
        }

        let dice_total = dice.0 + dice.1;
        self.advance(usize::from(dice_total), &mut events);
        self.resolve_tile(dice_total, &mut events);
        if self.phase == Phase::AwaitingRoll {
            self.end_turn(&mut events);
        }
        Ok(events)
    }

    /// Buys the tile the current player was just offered.
    pub(crate) fn buy(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, Phase::AwaitingBuyDecision)?;
        let position = self.current().position;
        let price = self.board[position].price().ok_or(Rejection::NotNow)?;
        let money_left = self
            .current()
            .money
            .checked_sub(price)
            .ok_or(Rejection::CannotAfford)?;

        self.current_mut().money = money_left;
        self.board[position].set_owner(Some(player));
        let mut events = vec![GameEvent::PropertyBought { player, position }];
        self.end_turn(&mut events);
        Ok(events)
    }

    /// Turns down the tile the current player was just offered.
    pub(crate) fn decline(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, Phase::AwaitingBuyDecision)?;
        let position = self.current().position;
        let mut events = vec![GameEvent::BuyDeclined { player, position }];
        self.end_turn(&mut events);
        Ok(events)
    }

    /// Plays for the current player, who took too long: rolls with these dice,
    /// or declines the tile they were offered.
    pub(crate) fn time_out(&mut self, dice: (u8, u8)) -> Result<Vec<GameEvent>, Rejection> {
        let player = self.current_player();
        let played = match self.phase {
            Phase::AwaitingRoll => self.roll(player, dice)?,
            Phase::AwaitingBuyDecision => self.decline(player)?,
            Phase::Over { .. } => return Err(Rejection::GameOver),
        };
        let mut events = vec![GameEvent::TurnTimedOut { player }];
        events.extend(played);
        Ok(events)
    }

    /// Takes a player out of the game. Allowed at any time, on anyone's turn.
    pub(crate) fn leave(&mut self, player: Uuid) -> Vec<GameEvent> {
        let mut events = vec![];
        let Some(seat) = self.players.iter().position(|p| p.id == player) else {
            return events;
        };
        if self.is_over() || self.players[seat].is_out {
            return events;
        }
        self.eliminate(seat, None);
        events.push(GameEvent::PlayerLeft { player });
        if seat == self.turn {
            self.end_turn(&mut events);
        } else {
            self.end_game_if_won(&mut events);
        }
        events
    }

    /// Gives every property to the current player, to test rent quickly.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_take_all_properties(
        &mut self,
        player: Uuid,
    ) -> Result<Vec<GameEvent>, Rejection> {
        if self.current().id != player {
            return Err(Rejection::NotYourTurn);
        }
        for tile in &mut self.board {
            if matches!(tile, Tile::Property { .. }) {
                tile.set_owner(Some(player));
            }
        }
        Ok(vec![])
    }

    /// Takes all of a player's money, so that the next bill ends their game.
    #[cfg(test)]
    pub(crate) fn make_broke(&mut self, player: Uuid) {
        for player in self.players.iter_mut().filter(|p| p.id == player) {
            player.money = 0;
        }
    }

    fn current(&self) -> &Player {
        &self.players[self.turn]
    }

    fn current_mut(&mut self) -> &mut Player {
        &mut self.players[self.turn]
    }

    fn expect(&self, player: Uuid, phase: Phase) -> Result<(), Rejection> {
        if self.is_over() {
            Err(Rejection::GameOver)
        } else if self.current().id != player {
            Err(Rejection::NotYourTurn)
        } else if self.phase != phase {
            Err(Rejection::NotNow)
        } else {
            Ok(())
        }
    }

    /// Moves the current player, paying out every GO tile reached on the way.
    fn advance(&mut self, steps: usize, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        let start = self.current().position;
        let position = (start + steps) % self.board.len();
        self.current_mut().position = position;
        events.push(GameEvent::Moved { player, position });

        for step in 1..=steps {
            if let Tile::Go { amount } = self.board[(start + step) % self.board.len()] {
                self.current_mut().money += amount;
                events.push(GameEvent::GoMoneyReceived { player, amount });
            }
        }
    }

    /// Applies the tile the current player stands on.
    fn resolve_tile(&mut self, dice_total: u8, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        let position = self.current().position;
        match &self.board[position] {
            tile @ (Tile::Property { .. } | Tile::Railroad { .. } | Tile::Utility { .. }) => {
                match tile.owner() {
                    Some(owner) if owner == player => {}
                    Some(owner) => {
                        let rent = self.rent_due(owner, dice_total);
                        self.pay_rent(owner, rent, events);
                    }
                    None => {
                        if tile.price().is_some_and(|p| p <= self.current().money) {
                            self.phase = Phase::AwaitingBuyDecision;
                            events.push(GameEvent::BuyOffered { player, position });
                        }
                    }
                }
            }
            Tile::Tax { price } | Tile::LuxuryTax { price } => self.pay_tax(*price, events),
            Tile::GoToJail => self.send_to_jail(events),
            // GO money is paid while moving. Chance cards don't exist yet.
            Tile::Go { .. } | Tile::Chance(_) | Tile::Jail | Tile::FreeParking => {}
        }
    }

    /// Rent for the tile the current player stands on.
    fn rent_due(&self, owner: Uuid, dice_total: u8) -> u32 {
        let owned_like = |is_kind: fn(&Tile) -> bool| {
            self.board
                .iter()
                .filter(|tile| is_kind(tile) && tile.owner() == Some(owner))
                .count()
        };
        match &self.board[self.current().position] {
            Tile::Property { rents, level, .. } => rents[level.clone() as usize],
            Tile::Railroad { rents, .. } => {
                // `rents[0]` is the rent for owning a single railroad.
                let owned = owned_like(|tile| matches!(tile, Tile::Railroad { .. }));
                rents[owned.clamp(1, rents.len()) - 1]
            }
            Tile::Utility { .. } => {
                let owned = owned_like(|tile| matches!(tile, Tile::Utility { .. }));
                u32::from(dice_total) * if owned > 1 { 10 } else { 4 }
            }
            _ => 0,
        }
    }

    fn pay_rent(&mut self, owner: Uuid, rent: u32, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        // A player who can't cover the rent hands over what they have left.
        let amount = rent.min(self.current().money);
        self.current_mut().money -= amount;
        if let Some(owner) = self.players.iter_mut().find(|p| p.id == owner) {
            owner.money += amount;
        }
        if amount > 0 {
            events.push(GameEvent::RentPaid {
                player,
                owner,
                amount,
            });
        }
        if amount < rent {
            self.go_bankrupt(Some(owner), events);
        }
    }

    fn pay_tax(&mut self, amount: u32, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        match self.current().money.checked_sub(amount) {
            Some(money_left) => {
                self.current_mut().money = money_left;
                events.push(GameEvent::TaxPaid { player, amount });
            }
            None => self.go_bankrupt(None, events),
        }
    }

    fn send_to_jail(&mut self, events: &mut Vec<GameEvent>) {
        // Jail ends the turn, even after a double.
        self.rolls_again = false;
        if let Some(jail) = self.board.iter().position(|t| matches!(t, Tile::Jail)) {
            self.current_mut().position = jail;
        }
        self.current_mut().jail_turns = JAIL_TURNS;
        events.push(GameEvent::SentToJail {
            player: self.current().id,
        });
    }

    fn go_bankrupt(&mut self, creditor: Option<Uuid>, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        self.eliminate(self.turn, creditor);
        events.push(GameEvent::WentBankrupt { player, creditor });
    }

    /// Marks a seat as out and hands its tiles to `heir`, or to the bank.
    fn eliminate(&mut self, seat: usize, heir: Option<Uuid>) {
        let player = &mut self.players[seat];
        player.is_out = true;
        player.money = 0;
        player.jail_turns = 0;
        let id = player.id;
        for tile in self.board.iter_mut().filter(|t| t.owner() == Some(id)) {
            tile.set_owner(heir);
            if let (None, Tile::Property { level, .. }) = (heir, tile) {
                *level = PropertyLevel::None;
            }
        }
    }

    /// Ends the game if a single player is left, and returns whether it did.
    fn end_game_if_won(&mut self, events: &mut Vec<GameEvent>) -> bool {
        let mut left = self.players.iter().filter(|p| !p.is_out);
        if let (Some(winner), None) = (left.next(), left.next()) {
            let winner = winner.id;
            events.push(GameEvent::GameOver { winner });
            self.phase = Phase::Over { winner };
        }
        self.is_over()
    }

    /// Starts the next turn, which is the same player's after a double.
    fn end_turn(&mut self, events: &mut Vec<GameEvent>) {
        if self.end_game_if_won(events) {
            return;
        }
        if !self.rolls_again || self.current().is_out {
            let seats = self.players.len();
            let next = (1..=seats)
                .map(|step| (self.turn + step) % seats)
                .find(|&seat| !self.players[seat].is_out);
            if let Some(next) = next {
                self.turn = next;
            }
            self.doubles_in_a_row = 0;
        }
        self.rolls_again = false;
        self.phase = Phase::AwaitingRoll;
        events.push(GameEvent::TurnStarted {
            player: self.current().id,
        });
    }
}

#[cfg(test)]
mod tests;
