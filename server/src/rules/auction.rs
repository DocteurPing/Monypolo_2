//! Auctions of tiles that the player who landed on them did not buy.

use super::Game;
use shared::protocol::{GameEvent, Phase, Rejection, MIN_RAISE};
use uuid::Uuid;

impl Game {
    /// Auctions the tile the current player stands on.
    pub(super) fn start_auction(&mut self, events: &mut Vec<GameEvent>) {
        let position = self.current().position;
        self.end_trade(events);
        self.phase = Phase::Auction {
            position,
            bid: 0,
            bidder: None,
            passed: vec![],
        };
        events.push(GameEvent::AuctionStarted { position });
        self.close_auction_if_decided(events);
    }

    /// Bids this much in total. Open to everyone, whoever's turn it is.
    pub(crate) fn bid(&mut self, player: Uuid, amount: u32) -> Result<Vec<GameEvent>, Rejection> {
        let money = self.expect_bidder(player)?;
        let Phase::Auction { bid, bidder, .. } = &mut self.phase else {
            return Err(Rejection::NotNow);
        };
        if amount < bid.saturating_add(MIN_RAISE) {
            return Err(Rejection::BidTooLow);
        }
        if amount > money {
            return Err(Rejection::CannotAfford);
        }
        *bid = amount;
        *bidder = Some(player);
        let mut events = vec![GameEvent::BidPlaced { player, amount }];
        self.close_auction_if_decided(&mut events);
        self.carry_on(&mut events);
        Ok(events)
    }

    /// Takes a player out of the current auction.
    pub(crate) fn pass_auction(&mut self, player: Uuid) -> Result<Vec<GameEvent>, Rejection> {
        self.expect_bidder(player)?;
        if let Phase::Auction { passed, .. } = &mut self.phase {
            passed.push(player);
        }
        let mut events = vec![GameEvent::AuctionPassed { player }];
        self.close_auction_if_decided(&mut events);
        self.carry_on(&mut events);
        Ok(events)
    }

    /// Ends the auction now, whoever could still bid.
    pub(super) fn close_auction(&mut self) -> Vec<GameEvent> {
        let mut events = vec![];
        self.sell_to_highest_bidder(&mut events);
        self.carry_on(&mut events);
        events
    }

    /// Drops what a player did in the auction, because they left the game.
    pub(super) fn leave_auction(&mut self, player: Uuid) {
        if let Phase::Auction {
            bid,
            bidder,
            passed,
            ..
        } = &mut self.phase
        {
            if *bidder == Some(player) {
                // Others may have passed only because of this bid.
                *bidder = None;
                *bid = 0;
                passed.clear();
            }
        }
    }

    /// Checks that a player can still bid or pass, and returns their money.
    fn expect_bidder(&self, player: Uuid) -> Result<u32, Rejection> {
        let Phase::Auction { bidder, passed, .. } = &self.phase else {
            return Err(if self.is_over() {
                Rejection::GameOver
            } else {
                Rejection::NotNow
            });
        };
        if passed.contains(&player) {
            return Err(Rejection::AlreadyPassed);
        }
        // Nobody has to outbid themselves.
        if *bidder == Some(player) {
            return Err(Rejection::NotNow);
        }
        let mut in_game = self.players.iter().filter(|p| !p.is_out);
        let player = in_game.find(|p| p.id == player);
        player.map(|p| p.money).ok_or(Rejection::NotNow)
    }

    /// Ends the auction once nobody can bid any more.
    pub(super) fn close_auction_if_decided(&mut self, events: &mut Vec<GameEvent>) {
        let Phase::Auction { bid, .. } = self.phase else {
            return;
        };
        let can_bid = |id| (self.expect_bidder(id)).is_ok_and(|money| money >= bid + MIN_RAISE);
        if !self.players.iter().any(|player| can_bid(player.id)) {
            self.sell_to_highest_bidder(events);
        }
    }

    fn sell_to_highest_bidder(&mut self, events: &mut Vec<GameEvent>) {
        let Phase::Auction {
            position,
            bid,
            bidder,
            ..
        } = self.phase
        else {
            return;
        };
        self.phase = Phase::AwaitingRoll;
        let winner = self.players.iter_mut().find(|p| Some(p.id) == bidder);
        events.push(match winner {
            Some(winner) => {
                // Nobody can spend anything during an auction.
                debug_assert!(winner.money >= bid);
                winner.money = winner.money.saturating_sub(bid);
                self.board[position].set_owner(bidder);
                GameEvent::AuctionWon {
                    player: winner.id,
                    position,
                    amount: bid,
                }
            }
            None => GameEvent::AuctionFailed { position },
        });
    }
}
