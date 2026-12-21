//! The trade that the player is putting together. The server only learns about
//! it once it is offered.

use shared::estate;
use shared::protocol::{GameSnapshot, TradeItems};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// What this player hands over.
    Give,
    /// What they get for it.
    Take,
}

impl Side {
    pub(crate) fn other(self) -> Side {
        match self {
            Side::Give => Side::Take,
            Side::Take => Side::Give,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TradeDraft {
    pub(crate) partner: Uuid,
    pub(crate) give: TradeItems,
    pub(crate) take: TradeItems,
}

impl TradeDraft {
    pub(crate) fn new(partner: Uuid) -> Self {
        TradeDraft {
            partner,
            give: TradeItems::default(),
            take: TradeItems::default(),
        }
    }

    pub(crate) fn items(&self, side: Side) -> &TradeItems {
        match side {
            Side::Give => &self.give,
            Side::Take => &self.take,
        }
    }

    pub(crate) fn items_mut(&mut self, side: Side) -> &mut TradeItems {
        match side {
            Side::Give => &mut self.give,
            Side::Take => &mut self.take,
        }
    }

    /// Who hands over what is on this side.
    pub(crate) fn giver(&self, side: Side, me: Uuid) -> Uuid {
        match side {
            Side::Give => me,
            Side::Take => self.partner,
        }
    }

    /// Trades with someone else, who doesn't have the same things.
    pub(crate) fn change_partner(&mut self, partner: Uuid) {
        if self.partner != partner {
            self.partner = partner;
            self.take = TradeItems::default();
        }
    }

    /// Money only goes one way: more on one side is first less on the other.
    pub(crate) fn change_money(&mut self, side: Side, by: i32, game: &GameSnapshot, me: Uuid) {
        let other = &mut self.items_mut(side.other()).money;
        let taken_back = (*other).min(by.max(0).unsigned_abs());
        *other -= taken_back;
        let by = by - taken_back as i32;
        let giver = game.player(self.giver(side, me));
        let most = giver.map_or(0, |player| player.money);
        let money = &mut self.items_mut(side).money;
        *money = money.saturating_add_signed(by).min(most);
    }

    /// Adds a tile, or removes it again. Tiles of someone else make them the
    /// one to trade with. Fails with the reason why it can't be traded.
    pub(crate) fn toggle_tile(
        &mut self,
        position: usize,
        game: &GameSnapshot,
        me: Uuid,
    ) -> Result<(), &'static str> {
        let owner = game.board.get(position).and_then(|tile| tile.owner());
        let owner = owner.ok_or("Nobody owns this tile")?;
        estate::check_tradable(&game.board, position, owner)
            .map_err(|_| "Houses of this color have to be sold first")?;
        let side = if owner == me {
            Side::Give
        } else {
            self.change_partner(owner);
            Side::Take
        };
        let tiles = &mut self.items_mut(side).tiles;
        if tiles.contains(&position) {
            tiles.retain(|&tile| tile != position);
        } else {
            tiles.push(position);
        }
        Ok(())
    }

    /// Drops what is no longer possible after the game has changed.
    pub(crate) fn update(&mut self, game: &GameSnapshot, me: Uuid) {
        for side in [Side::Give, Side::Take] {
            let Some(giver) = game.player(self.giver(side, me)) else {
                continue;
            };
            let items = self.items_mut(side);
            items.money = items.money.min(giver.money);
            items.jail_cards = items.jail_cards.min(giver.jail_cards);
            let is_tradable =
                |tile: &usize| estate::check_tradable(&game.board, *tile, giver.id).is_ok();
            items.tiles.retain(is_tradable);
        }
    }
}

#[cfg(test)]
mod tests;
