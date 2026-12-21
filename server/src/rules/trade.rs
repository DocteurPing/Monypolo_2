//! Trades between the current player and someone else.

use super::{money::can_raise_money, Game, Player};
use shared::board::Tile;
use shared::estate;
use shared::protocol::{GameEvent, Phase, Rejection, Trade, TradeItems};
use uuid::Uuid;

impl Game {
    /// Offers a trade, in place of the last one. The game doesn't wait for an
    /// answer: the offer is gone as soon as the current player goes on, or no
    /// longer has what they would give.
    pub(crate) fn offer_trade(
        &mut self,
        player: Uuid,
        to: Uuid,
        give: TradeItems,
        take: TradeItems,
    ) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, can_raise_money)?;
        if self.trades_left() == 0 {
            return Err(Rejection::TooManyTrades);
        }
        let trade = Trade {
            id: self.last_trade_id + 1,
            from: player,
            to,
            give,
            take,
        };
        self.check_trade(&trade)?;
        self.last_trade_id = trade.id;
        self.trades_this_turn += 1;
        self.trade = Some(trade.clone());
        Ok(vec![GameEvent::TradeOffered { trade }])
    }

    pub(crate) fn withdraw_trade(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.trade
            .take_if(|trade| trade.from == player)
            .map(|trade| vec![GameEvent::TradeWithdrawn { trade }])
            .ok_or(Rejection::NoSuchTrade)
    }

    /// Withdraws the open offer, if there is one, because the turn goes on.
    pub(super) fn end_trade(&mut self, events: &mut Vec<GameEvent>) {
        if let Some(trade) = self.trade.take() {
            events.push(GameEvent::TradeWithdrawn { trade });
        }
    }

    /// Withdraws the offer if nobody could accept it any more. Has to be called
    /// when the current player has spent something while it may be open.
    pub(super) fn withdraw_impossible_trade(&mut self, events: &mut Vec<GameEvent>) {
        let is_possible = |trade: &Trade| self.check_trade(trade).is_ok();
        if !self.trade.as_ref().is_some_and(is_possible) {
            self.end_trade(events);
        }
    }

    /// Accepts or declines the trade with this id.
    pub(crate) fn answer_trade(
        &mut self,
        player: Uuid,
        id: u32,
        accept: bool,
    ) -> Result<Vec<GameEvent>, Rejection> {
        let trade = self.trade.as_ref();
        let trade = trade.filter(|trade| trade.to == player && trade.id == id);
        let trade = trade.ok_or(Rejection::NoSuchTrade)?.clone();
        if !accept {
            self.trade = None;
            return Ok(vec![GameEvent::TradeDeclined { trade }]);
        }
        // It would have been withdrawn otherwise, but this is too important.
        self.check_trade(&trade)?;
        self.trade = None;
        hand_over_tiles(&mut self.board, &trade);
        self.hand_over_rest(trade.from, trade.to, &trade.give);
        self.hand_over_rest(trade.to, trade.from, &trade.take);
        let mut events = vec![GameEvent::TradeDone { trade }];
        self.settle_bill(&mut events);
        Ok(events)
    }

    /// Checks that both sides have what they would give.
    pub(super) fn check_trade(&self, trade: &Trade) -> Result<(), Rejection> {
        let has = |player: &Player, items: &TradeItems| {
            let is_listed_once = |(i, tile)| !items.tiles[..i].contains(tile);
            let mut tiles = items.tiles.iter();
            player.money >= items.money
                && player.jail_cards.len() >= usize::from(items.jail_cards)
                && items.tiles.iter().enumerate().all(is_listed_once)
                && tiles.all(|&tile| estate::check_tradable(&self.board, tile, player.id).is_ok())
        };
        let in_game = |id| self.players.iter().find(|p| p.id == id && !p.is_out);
        let (Some(from), Some(to)) = (in_game(trade.from), in_game(trade.to)) else {
            return Err(Rejection::InvalidTrade);
        };
        let is_valid = from.id != to.id
            // Nothing for something is no trade.
            && !trade.give.is_empty()
            && !trade.take.is_empty()
            && has(from, &trade.give)
            && has(to, &trade.take);
        if !is_valid {
            return Err(Rejection::InvalidTrade);
        }
        if let Phase::AwaitingPayment { amount, .. } = self.phase {
            // Nobody can give things away to keep them from their creditor.
            let mut board = self.board.clone();
            hand_over_tiles(&mut board, trade);
            let money = from.money - trade.give.money + trade.take.money;
            if money + estate::raisable(&board, from.id) < amount {
                return Err(Rejection::TradeLeavesDebt);
            }
        }
        Ok(())
    }

    /// Moves everything but the tiles from one player to another.
    fn hand_over_rest(&mut self, from: Uuid, to: Uuid, items: &TradeItems) {
        let mut jail_cards = vec![];
        if let Some(from) = self.players.iter_mut().find(|p| p.id == from) {
            from.money -= items.money;
            jail_cards = from
                .jail_cards
                .split_off(from.jail_cards.len() - usize::from(items.jail_cards));
        }
        if let Some(to) = self.players.iter_mut().find(|p| p.id == to) {
            to.money += items.money;
            to.jail_cards.extend(jail_cards);
        }
    }
}

fn hand_over_tiles(board: &mut [Tile], trade: &Trade) {
    for &tile in &trade.give.tiles {
        board[tile].set_owner(Some(trade.to));
    }
    for &tile in &trade.take.tiles {
        board[tile].set_owner(Some(trade.from));
    }
}
