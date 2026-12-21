//! The rules of the game, with no networking and no randomness.
//!
//! The caller passes in the dice and the decks of cards, and gets back the
//! [`GameEvent`]s that resulted, in order. The same calls always give the same
//! game, so every rule can be tested with exact rolls.

mod auction;
mod cards;
mod money;
mod trade;

pub(crate) use cards::Decks;

use money::Bill;
use shared::board::Tile;
use shared::estate;
use shared::protocol::{CardDeck, GameEvent, Phase, Rejection, Trade, JAIL_FINE, TRADES_PER_TURN};
use uuid::Uuid;

const STARTING_MONEY: u32 = 1500;
/// Rolls that a jailed player has to get a double. Then they have to pay.
const JAIL_TURNS: u8 = 3;
/// Doubles in a row that send a player to jail.
const DOUBLES_LIMIT: u8 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Player {
    pub(crate) id: Uuid,
    pub(crate) money: u32,
    pub(crate) position: usize,
    /// Failed rolls left before release. 0 means the player is not in jail.
    pub(crate) jail_turns: u8,
    /// Cards to leave jail with, by the deck they go back to.
    pub(crate) jail_cards: Vec<CardDeck>,
    /// Bankrupt, or left the game. The seat is kept so turn order never shifts.
    pub(crate) is_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Game {
    players: Vec<Player>,
    board: Vec<Tile>,
    decks: Decks,
    /// Index in `players` of whoever's turn it is.
    turn: usize,
    phase: Phase,
    doubles_in_a_row: u8,
    /// The current player rolled a double and plays again.
    rolls_again: bool,
    /// What the current player can't pay yet, during [`Phase::AwaitingPayment`].
    bill: Option<Bill>,
    /// What the current player rolled, if they still have to pay for leaving
    /// jail before they move.
    moves_after_paying: Option<u8>,
    /// The trade that is waiting for an answer. The current player offered it.
    trade: Option<Trade>,
    trades_this_turn: u8,
    last_trade_id: u32,
}

/// What a player pays for a tile, which a card can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Toll {
    Normal,
    Double,
    TenTimesDice,
}

impl Game {
    /// Starts a game where `player_ids[first]` plays first.
    pub(crate) fn new(player_ids: &[Uuid], board: Vec<Tile>, decks: Decks, first: usize) -> Self {
        debug_assert!(first < player_ids.len());
        Self {
            players: player_ids
                .iter()
                .map(|&id| Player {
                    id,
                    money: STARTING_MONEY,
                    position: 0,
                    jail_turns: 0,
                    jail_cards: vec![],
                    is_out: false,
                })
                .collect(),
            board,
            decks,
            turn: first,
            phase: Phase::AwaitingRoll,
            doubles_in_a_row: 0,
            rolls_again: false,
            bill: None,
            moves_after_paying: None,
            trade: None,
            trades_this_turn: 0,
            last_trade_id: 0,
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

    pub(crate) fn phase(&self) -> &Phase {
        &self.phase
    }

    pub(crate) fn trade(&self) -> Option<&Trade> {
        self.trade.as_ref()
    }

    /// How many more the current player can offer during this turn.
    pub(crate) fn trades_left(&self) -> u8 {
        TRADES_PER_TURN.saturating_sub(self.trades_this_turn)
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
        self.expect(player, |phase| *phase == Phase::AwaitingRoll)?;
        let mut events = vec![];
        self.end_trade(&mut events);
        events.push(GameEvent::DiceRolled { player, dice });
        let is_double = dice.0 == dice.1;
        let dice_total = dice.0 + dice.1;

        if self.current().jail_turns > 0 {
            if is_double {
                // Leaving jail on a double moves the player but gives no extra turn.
                self.leave_jail(&mut events);
            } else {
                self.current_mut().jail_turns -= 1;
                if self.current().jail_turns > 0 {
                    self.end_turn(&mut events);
                    return Ok(events);
                }
                self.leave_jail(&mut events);
                self.moves_after_paying = Some(dice_total);
                self.charge(Bill::Fine(JAIL_FINE), &mut events);
                self.carry_on(&mut events);
                return Ok(events);
            }
        } else if is_double {
            self.doubles_in_a_row += 1;
            if self.doubles_in_a_row == DOUBLES_LIMIT {
                self.send_to_jail(&mut events);
                self.end_turn(&mut events);
                return Ok(events);
            }
            self.rolls_again = true;
        }

        self.move_by(dice_total, &mut events);
        self.carry_on(&mut events);
        Ok(events)
    }

    /// Pays to leave jail before rolling.
    pub(crate) fn pay_jail_fine(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect_jailed(player)?;
        self.spend(JAIL_FINE)?;
        let mut events = vec![GameEvent::FinePaid {
            player,
            amount: JAIL_FINE,
        }];
        self.leave_jail(&mut events);
        self.withdraw_impossible_trade(&mut events);
        Ok(events)
    }

    /// Uses a card to leave jail before rolling.
    pub(crate) fn use_jail_card(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect_jailed(player)?;
        let deck = self.current_mut().jail_cards.pop();
        self.decks.put_back(deck.ok_or(Rejection::NoJailCard)?);
        let mut events = vec![GameEvent::JailCardUsed { player }];
        self.leave_jail(&mut events);
        self.withdraw_impossible_trade(&mut events);
        Ok(events)
    }

    /// Buys the tile the current player was just offered.
    pub(crate) fn buy(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, |phase| *phase == Phase::AwaitingBuyDecision)?;
        let position = self.current().position;
        let price = self.board[position].price().ok_or(Rejection::NotNow)?;
        self.spend(price)?;
        self.board[position].set_owner(Some(player));
        let mut events = vec![GameEvent::PropertyBought { player, position }];
        self.end_turn(&mut events);
        Ok(events)
    }

    /// Turns down the tile the current player was just offered, and starts its
    /// auction.
    pub(crate) fn decline(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, |phase| *phase == Phase::AwaitingBuyDecision)?;
        let position = self.current().position;
        let mut events = vec![GameEvent::BuyDeclined { player, position }];
        self.start_auction(&mut events);
        self.carry_on(&mut events);
        Ok(events)
    }

    /// Plays for whoever took too long: rolls with these dice, declines the
    /// offered tile, raises the money that is due, or closes the auction.
    pub(crate) fn time_out(&mut self, dice: (u8, u8)) -> Result<Vec<GameEvent>, Rejection> {
        let player = self.current_player();
        let played = match self.phase {
            Phase::AwaitingRoll => self.roll(player, dice)?,
            Phase::AwaitingBuyDecision => self.decline(player)?,
            Phase::AwaitingPayment { .. } => self.raise_money(),
            // This is how auctions end, so nobody was too slow.
            Phase::Auction { .. } => return Ok(self.close_auction()),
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
        if (self.trade.as_ref()).is_some_and(|trade| trade.from == player || trade.to == player) {
            self.trade = None;
        }
        if self.end_game_if_won(&mut events) {
            return events;
        }
        if matches!(self.phase, Phase::Auction { .. }) {
            // The others can go on, even if it was this player's turn.
            self.leave_auction(player);
            self.close_auction_if_decided(&mut events);
            self.carry_on(&mut events);
        } else if seat == self.turn {
            self.end_turn(&mut events);
        } else if self.bill.as_ref().and_then(Bill::creditor) == Some(player) {
            self.owe_the_bank();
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

    /// Checks that it is this player's turn, in a phase that fits.
    fn expect(&self, player: Uuid, fits: impl Fn(&Phase) -> bool) -> Result<(), Rejection> {
        if self.is_over() {
            Err(Rejection::GameOver)
        } else if matches!(self.phase, Phase::Auction { .. }) {
            Err(Rejection::NotNow)
        } else if self.current().id != player {
            Err(Rejection::NotYourTurn)
        } else if !fits(&self.phase) {
            Err(Rejection::NotNow)
        } else {
            Ok(())
        }
    }

    fn expect_jailed(&self, player: Uuid) -> Result<(), Rejection> {
        self.expect(player, |phase| *phase == Phase::AwaitingRoll)?;
        if self.current().jail_turns == 0 {
            return Err(Rejection::NotInJail);
        }
        Ok(())
    }

    /// Goes on after something was dealt with, unless the game has to wait for
    /// something else now.
    fn carry_on(&mut self, events: &mut Vec<GameEvent>) {
        if self.phase != Phase::AwaitingRoll {
            return;
        }
        if let Some(dice_total) = self.moves_after_paying.take() {
            if !self.current().is_out {
                self.move_by(dice_total, events);
            }
        }
        if self.phase == Phase::AwaitingRoll {
            self.end_turn(events);
        }
    }

    fn move_by(&mut self, dice_total: u8, events: &mut Vec<GameEvent>) {
        self.advance(usize::from(dice_total), events);
        self.resolve_tile(dice_total, Toll::Normal, events);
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
    fn resolve_tile(&mut self, dice_total: u8, toll: Toll, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        let position = self.current().position;
        match &self.board[position] {
            tile @ (Tile::Property { .. } | Tile::Railroad { .. } | Tile::Utility { .. }) => {
                match tile.owner() {
                    Some(owner) if owner == player => {}
                    Some(owner) => {
                        let amount = match (estate::rent(&self.board, position), toll) {
                            (None, _) => 0,
                            (Some(rent), Toll::Normal) => rent.amount(dice_total),
                            (Some(rent), Toll::Double) => 2 * rent.amount(dice_total),
                            (Some(_), Toll::TenTimesDice) => 10 * u32::from(dice_total),
                        };
                        self.charge(Bill::Rent { owner, amount }, events);
                    }
                    None => {
                        let can_raise =
                            self.current().money + estate::raisable(&self.board, player);
                        if tile.price().is_some_and(|price| price <= can_raise) {
                            self.phase = Phase::AwaitingBuyDecision;
                            events.push(GameEvent::BuyOffered { player, position });
                        } else {
                            self.start_auction(events);
                        }
                    }
                }
            }
            Tile::Tax { price } | Tile::LuxuryTax { price } => {
                self.charge(Bill::Tax(*price), events);
            }
            Tile::GoToJail => self.send_to_jail(events),
            Tile::Chance => self.draw_card(CardDeck::Chance, dice_total, events),
            Tile::CommunityChest => self.draw_card(CardDeck::CommunityChest, dice_total, events),
            // GO money is paid while moving.
            Tile::Go { .. } | Tile::Jail | Tile::FreeParking => {}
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

    fn leave_jail(&mut self, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        self.current_mut().jail_turns = 0;
        events.push(GameEvent::FreedFromJail { player });
    }

    fn go_bankrupt(&mut self, creditor: Option<Uuid>, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        self.eliminate(self.turn, creditor);
        events.push(GameEvent::WentBankrupt { player, creditor });
    }

    /// Marks a seat as out and hands what it has to `heir`, or to the bank.
    fn eliminate(&mut self, seat: usize, heir: Option<Uuid>) {
        let player = &mut self.players[seat];
        player.is_out = true;
        player.money = 0;
        player.jail_turns = 0;
        let id = player.id;
        let jail_cards = std::mem::take(&mut player.jail_cards);
        if let Some(heir) = self.players.iter_mut().find(|p| Some(p.id) == heir) {
            heir.jail_cards.extend(jail_cards);
        } else {
            for deck in jail_cards {
                self.decks.put_back(deck);
            }
        }
        for tile in self.board.iter_mut().filter(|t| t.owner() == Some(id)) {
            tile.set_owner(heir);
            if heir.is_none() {
                tile.set_houses(0);
                if let Some(deed) = tile.deed_mut() {
                    deed.is_mortgaged = false;
                }
            }
        }
    }

    /// Ends the game although several players are left. The richest of them wins.
    pub(crate) fn end_early(&mut self) -> Vec<GameEvent> {
        let mut events = vec![];
        let wealth = |player: &Player| player.money + estate::raisable(&self.board, player.id);
        let left = self.players.iter().filter(|p| !p.is_out);
        // The first of those who have the same.
        let winner = left.rev().max_by_key(|player| wealth(player));
        if let Some(winner) = winner.map(|winner| winner.id) {
            self.end_game(winner, &mut events);
        }
        events
    }

    /// Ends the game if a single player is left, and returns whether it did.
    fn end_game_if_won(&mut self, events: &mut Vec<GameEvent>) -> bool {
        let mut left = self.players.iter().filter(|p| !p.is_out);
        if let (Some(winner), None) = (left.next(), left.next()) {
            self.end_game(winner.id, events);
        }
        self.is_over()
    }

    fn end_game(&mut self, winner: Uuid, events: &mut Vec<GameEvent>) {
        events.push(GameEvent::GameOver { winner });
        self.phase = Phase::Over { winner };
        self.bill = None;
        self.moves_after_paying = None;
        self.trade = None;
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
        self.bill = None;
        self.moves_after_paying = None;
        self.end_trade(events);
        self.trades_this_turn = 0;
        self.phase = Phase::AwaitingRoll;
        events.push(GameEvent::TurnStarted {
            player: self.current().id,
        });
    }
}

#[cfg(test)]
mod tests;
