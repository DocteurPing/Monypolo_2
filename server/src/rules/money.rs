//! Paying, and raising the money for it with houses and mortgages.

use super::Game;
use shared::estate;
use shared::protocol::{GameEvent, Phase, Rejection};
use uuid::Uuid;

/// Something the current player has to pay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bill {
    Rent {
        owner: Uuid,
        amount: u32,
    },
    Tax(u32),
    /// For leaving jail, or because of a card.
    Fine(u32),
}

impl Bill {
    fn amount(self) -> u32 {
        match self {
            Bill::Rent { amount, .. } | Bill::Tax(amount) | Bill::Fine(amount) => amount,
        }
    }

    /// Who gets the money, if it isn't the bank.
    pub(super) fn creditor(&self) -> Option<Uuid> {
        match self {
            Bill::Rent { owner, .. } => Some(*owner),
            Bill::Tax(_) | Bill::Fine(_) => None,
        }
    }
}

impl Game {
    /// Builds a house, or a hotel after the fourth one.
    pub(crate) fn build(
        &mut self,
        player: Uuid,
        position: usize,
    ) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, can_invest)?;
        let cost = estate::build_cost(&self.board, position, player)?;
        self.spend(cost)?;
        let houses = self.board[position].houses() + 1;
        self.board[position].set_houses(houses);
        let mut events = vec![GameEvent::HouseBuilt {
            player,
            position,
            houses,
            cost,
        }];
        self.withdraw_impossible_trade(&mut events);
        Ok(events)
    }

    pub(crate) fn sell_house(
        &mut self,
        player: Uuid,
        position: usize,
    ) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, can_raise_money)?;
        let mut events = vec![];
        self.sell_house_at(position, &mut events)?;
        self.settle_bill(&mut events);
        Ok(events)
    }

    pub(crate) fn mortgage(
        &mut self,
        player: Uuid,
        position: usize,
    ) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, can_raise_money)?;
        let mut events = vec![];
        self.mortgage_at(position, &mut events)?;
        self.settle_bill(&mut events);
        Ok(events)
    }

    pub(crate) fn lift_mortgage(
        &mut self,
        player: Uuid,
        position: usize,
    ) -> Result<Vec<GameEvent>, Rejection> {
        self.expect(player, can_invest)?;
        let cost = estate::lift_cost(&self.board, position, player)?;
        self.spend(cost)?;
        self.set_mortgaged(position, false);
        let mut events = vec![GameEvent::MortgageLifted {
            player,
            position,
            cost,
        }];
        self.withdraw_impossible_trade(&mut events);
        Ok(events)
    }

    /// Takes money from the current player, if they have enough.
    pub(super) fn spend(&mut self, amount: u32) -> Result<(), Rejection> {
        let money_left = self.current().money.checked_sub(amount);
        self.current_mut().money = money_left.ok_or(Rejection::CannotAfford)?;
        Ok(())
    }

    /// Has the current player pay a bill. If they don't have the money, the game
    /// waits for them to raise it, and if they can't, they are bankrupt.
    pub(super) fn charge(&mut self, bill: Bill, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        let money = self.current().money;
        let (amount, creditor) = (bill.amount(), bill.creditor());
        if money >= amount {
            self.pay(bill, events);
        } else if money + estate::raisable(&self.board, player) >= amount {
            self.phase = Phase::AwaitingPayment { amount, creditor };
            self.bill = Some(bill);
            events.push(GameEvent::PaymentDue {
                player,
                amount,
                creditor,
            });
        } else {
            while let Some(position) = self.find_tile(estate::house_value) {
                let sold = self.sell_house_at(position, events);
                debug_assert!(sold.is_ok());
            }
            // They hand over what they have left.
            if let Bill::Rent { owner, .. } = bill {
                let amount = self.current().money;
                self.pay(Bill::Rent { owner, amount }, events);
            }
            self.go_bankrupt(creditor, events);
        }
    }

    /// Pays a bill that the current player can afford.
    fn pay(&mut self, bill: Bill, events: &mut Vec<GameEvent>) {
        let player = self.current().id;
        let amount = bill.amount();
        if amount == 0 {
            return;
        }
        self.current_mut().money -= amount;
        events.push(match bill {
            Bill::Rent { owner, amount } => {
                if let Some(owner) = self.players.iter_mut().find(|p| p.id == owner) {
                    owner.money += amount;
                }
                GameEvent::RentPaid {
                    player,
                    owner,
                    amount,
                }
            }
            Bill::Tax(amount) => GameEvent::TaxPaid { player, amount },
            Bill::Fine(amount) => GameEvent::FinePaid { player, amount },
        });
    }

    /// Pays what is due as soon as there is enough money, and goes on. Returns
    /// whether it did.
    pub(super) fn settle_bill(&mut self, events: &mut Vec<GameEvent>) -> bool {
        let money = self.current().money;
        let Some(bill) = self.bill.take_if(|bill| bill.amount() <= money) else {
            return false;
        };
        self.phase = Phase::AwaitingRoll;
        self.pay(bill, events);
        self.carry_on(events);
        true
    }

    /// The player that had to be paid is gone, so the bank gets the money.
    pub(super) fn owe_the_bank(&mut self) {
        if let Some(bill) = &mut self.bill {
            let amount = bill.amount();
            *bill = Bill::Fine(amount);
            self.phase = Phase::AwaitingPayment {
                amount,
                creditor: None,
            };
        }
    }

    /// Raises the money that is due for a player who took too long. Houses are
    /// only sold once there is nothing left to mortgage.
    pub(super) fn raise_money(&mut self) -> Vec<GameEvent> {
        let mut events = vec![];
        loop {
            let raised = if let Some(position) = self.find_tile(estate::mortgage_value) {
                self.mortgage_at(position, &mut events)
            } else if let Some(position) = self.find_tile(estate::house_value) {
                self.sell_house_at(position, &mut events)
            } else {
                Err(Rejection::CannotAfford)
            };
            if raised.is_err() {
                // Bills that can't be paid never get this far.
                debug_assert!(false, "a bill can't be paid");
                let creditor = self.bill.take().and_then(|bill| bill.creditor());
                self.go_bankrupt(creditor, &mut events);
                self.end_turn(&mut events);
                return events;
            }
            if self.settle_bill(&mut events) {
                return events;
            }
        }
    }

    /// The first tile with which the current player can do something.
    fn find_tile(
        &self,
        action: fn(&[shared::board::Tile], usize, Uuid) -> Result<u32, Rejection>,
    ) -> Option<usize> {
        let player = self.current().id;
        (0..self.board.len()).find(|&position| action(&self.board, position, player).is_ok())
    }

    fn sell_house_at(
        &mut self,
        position: usize,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), Rejection> {
        let player = self.current().id;
        let amount = estate::house_value(&self.board, position, player)?;
        let houses = self.board[position].houses() - 1;
        self.board[position].set_houses(houses);
        self.current_mut().money += amount;
        events.push(GameEvent::HousesSold {
            player,
            position,
            houses,
            amount,
        });
        Ok(())
    }

    fn mortgage_at(
        &mut self,
        position: usize,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), Rejection> {
        let player = self.current().id;
        let amount = estate::mortgage_value(&self.board, position, player)?;
        self.set_mortgaged(position, true);
        self.current_mut().money += amount;
        events.push(GameEvent::TileMortgaged {
            player,
            position,
            amount,
        });
        Ok(())
    }

    fn set_mortgaged(&mut self, position: usize, is_mortgaged: bool) {
        if let Some(deed) = self.board[position].deed_mut() {
            deed.is_mortgaged = is_mortgaged;
        }
    }
}

/// When the current player can spend money on their tiles.
fn can_invest(phase: &Phase) -> bool {
    matches!(phase, Phase::AwaitingRoll | Phase::AwaitingBuyDecision)
}

/// When the current player can get money for their tiles.
pub(super) fn can_raise_money(phase: &Phase) -> bool {
    can_invest(phase) || matches!(phase, Phase::AwaitingPayment { .. })
}
