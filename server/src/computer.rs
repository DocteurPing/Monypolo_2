//! How computer players play.
//!
//! They know no more than people do: they look at the [`GameSnapshot`] that
//! everyone gets, and answer with the same messages. The rules then treat them
//! like anyone else.

use rand::Rng;
use shared::board::{Group, Tile, HOTEL};
use shared::estate;
use shared::protocol::{
    ClientMessage, GameSnapshot, Phase, PlayerSnapshot, Rejection, Trade, TradeItems, JAIL_FINE,
    MIN_RAISE, TRADES_PER_TURN,
};
use uuid::Uuid;

/// All with another initial, as that is what the board shows. There are enough
/// for every seat, even if people have some of these names.
const NAMES: [&str; 6] = ["Bolt", "Chip", "Dot", "Gizmo", "Pixel", "Sprocket"];

/// Money that is only spent to get a full color.
const POCKET_MONEY: u32 = 100;
/// The most that is saved for the rent of others.
const MOST_SAVINGS: u32 = 500;
/// What it takes to pay back a mortgage that brings nothing but its rent.
const SPARE_MONEY: u32 = 300;
/// Rents from which on jail is the best place to be.
const HIGH_RENT: u32 = 200;
/// What both sides have to gain from a trade before it is offered. Every trade
/// makes both richer by this much, so they can't go back and forth forever.
const LEAST_GAIN: i64 = 20;
/// People are only asked for a trade in one out of this many turns, as they may
/// have said no to it before.
const PATIENCE: u32 = 4;
/// What the dice show on average.
const USUAL_ROLL: u8 = 7;

/// A name for a computer player that none of the others has.
pub(crate) fn free_name(taken: &[&str]) -> &'static str {
    let mut names = NAMES.into_iter();
    names.find(|name| !taken.contains(name)).unwrap_or(NAMES[0])
}

/// What this player does now, or `None` if the game isn't waiting for them.
pub(crate) fn decide(game: &GameSnapshot, me: Uuid, rng: &mut impl Rng) -> Option<ClientMessage> {
    let me = game.player(me).filter(|player| !player.is_out)?;
    let mind = Mind { game, me };
    match (&game.phase, &game.trade) {
        (Phase::Over { .. }, _) => None,
        (
            Phase::Auction {
                position,
                bid,
                bidder,
                passed,
            },
            _,
        ) => {
            let is_asked = *bidder != Some(me.id) && !passed.contains(&me.id);
            is_asked.then(|| mind.bid(*position, *bid))
        }
        (_, Some(trade)) if trade.to == me.id => Some(ClientMessage::AnswerTrade {
            id: trade.id,
            accept: mind.is_good_for(trade, me),
        }),
        // Only decided once there was enough time to answer.
        (_, Some(trade)) if trade.from == me.id => Some(ClientMessage::WithdrawTrade),
        _ if game.current_player != me.id => None,
        (Phase::AwaitingRoll, _) => Some(mind.prepare_roll(rng)),
        (Phase::AwaitingBuyDecision, _) => Some(mind.buy()),
        (Phase::AwaitingPayment { amount, .. }, _) => mind.raise_money(*amount),
    }
}

/// A computer player who looks at the game.
struct Mind<'a> {
    game: &'a GameSnapshot,
    me: &'a PlayerSnapshot,
}

/// Checks whether something can be done with a tile, and for how much money.
type Check = fn(&[Tile], usize, Uuid) -> Result<u32, Rejection>;

impl Mind<'_> {
    /// Something useful before rolling, or the roll itself.
    fn prepare_roll(&self, rng: &mut impl Rng) -> ClientMessage {
        let is_in_color = |position: usize| self.is_in_full_color(position);
        let savings = self.savings();
        self.leave_jail()
            .or_else(|| self.find_trade(rng))
            // Nothing can be built on a color with a mortgage.
            .or_else(|| self.lift_mortgage(savings, is_in_color))
            .or_else(|| self.build(savings))
            .or_else(|| self.lift_mortgage(savings + SPARE_MONEY, |_| true))
            .unwrap_or(ClientMessage::Roll)
    }

    /// Jail costs time while there is something to buy. Later on it is safe.
    fn leave_jail(&self) -> Option<ClientMessage> {
        let is_buyable = |tile: &Tile| tile.deed().is_some_and(|deed| deed.owner.is_none());
        let is_worth_it = self.game.board.iter().any(is_buyable) && self.highest_rent() < HIGH_RENT;
        if self.me.jail_turns == 0 || !is_worth_it {
            None
        } else if self.me.jail_cards > 0 {
            Some(ClientMessage::UseJailCard)
        } else {
            let can_afford = self.me.money >= JAIL_FINE + POCKET_MONEY;
            can_afford.then_some(ClientMessage::PayJailFine)
        }
    }

    /// Builds where a house adds the most rent for its price.
    fn build(&self, savings: u32) -> Option<ClientMessage> {
        let budget = self.me.money.checked_sub(savings)?;
        let sites = self.possible(estate::build_cost).into_iter();
        let affordable = sites.filter(|(_, cost)| *cost <= budget);
        let (position, _) = affordable.max_by_key(|&(position, cost)| {
            let Tile::Property { rents, houses, .. } = &self.game.board[position] else {
                return 0;
            };
            let next = usize::from((houses + 1).min(HOTEL));
            1000 * (rents[next] - rents[next - 1]) / cost
        })?;
        Some(ClientMessage::Build { position })
    }

    /// Pays back a mortgage, if this much money is left after that.
    fn lift_mortgage(
        &self,
        savings: u32,
        is_wanted: impl Fn(usize) -> bool,
    ) -> Option<ClientMessage> {
        let budget = self.me.money.checked_sub(savings)?;
        let tiles = self.possible(estate::lift_cost).into_iter();
        let wanted = tiles.filter(|&(position, cost)| cost <= budget && is_wanted(position));
        let (position, _) = wanted.min_by_key(|(_, cost)| *cost)?;
        Some(ClientMessage::LiftMortgage { position })
    }

    /// Buys the offered tile, or lets it be auctioned.
    fn buy(&self) -> ClientMessage {
        let position = self.me.position;
        let price = self.game.board[position].price().unwrap_or(u32::MAX);
        let is_key = self.is_key(position);
        let to_keep = if is_key { 0 } else { POCKET_MONEY / 2 };
        if self.me.money >= price.saturating_add(to_keep) {
            return ClientMessage::Buy;
        }
        // Such tiles are worth a few mortgages.
        let mortgage = is_key.then(|| self.mortgage_to_buy(position, price));
        mortgage.flatten().unwrap_or(ClientMessage::Decline)
    }

    /// The first step to afford a tile, if there is a way that leaves every
    /// color as it is.
    fn mortgage_to_buy(&self, position: usize, price: u32) -> Option<ClientMessage> {
        let color_of = |tile: usize| self.game.board[tile].group();
        let mut tiles = self.possible(estate::mortgage_value);
        tiles.retain(|&(tile, _)| {
            let is_same_color = color_of(tile).is_some() && color_of(tile) == color_of(position);
            !is_same_color && !self.is_in_full_color(tile)
        });
        let missing = price.saturating_sub(self.me.money);
        let is_enough = tiles.iter().map(|(_, value)| value).sum::<u32>() >= missing;
        let position = best_to_raise(&tiles, missing).filter(|_| is_enough)?;
        Some(ClientMessage::Mortgage { position })
    }

    /// Bids up to what the tile is worth. The steps are large enough to get
    /// there soon.
    fn bid(&self, position: usize, bid: u32) -> ClientMessage {
        let price = self.game.board[position].price().unwrap_or(0);
        let (value, to_keep) = if self.is_key(position) {
            // At least enough to make it expensive for whoever needs it.
            (self.value_of(position).max(price * 3 / 2), 0)
        } else {
            (self.value_of(position), POCKET_MONEY)
        };
        let limit = value.min(self.me.money.saturating_sub(to_keep));
        if bid + MIN_RAISE > limit {
            return ClientMessage::PassAuction;
        }
        let step = (price / 10).next_multiple_of(10).max(MIN_RAISE);
        ClientMessage::Bid {
            amount: (bid + step).min(limit),
        }
    }

    /// The first step to have this much money: a mortgage, or a house to sell.
    fn raise_money(&self, amount: u32) -> Option<ClientMessage> {
        let missing = amount.saturating_sub(self.me.money);
        let (in_color, single): (Vec<_>, Vec<_>) = self
            .possible(estate::mortgage_value)
            .into_iter()
            .partition(|&(position, _)| self.is_in_full_color(position));
        let tile = best_to_raise(&single, missing).or_else(|| best_to_raise(&in_color, missing));
        if let Some(position) = tile {
            return Some(ClientMessage::Mortgage { position });
        }
        // Half of what a house has cost is lost, so they go last.
        let position = best_to_raise(&self.possible(estate::house_value), missing)?;
        Some(ClientMessage::SellHouse { position })
    }

    /// The best trade that the other side should like too. There is one try per
    /// turn.
    fn find_trade(&self, rng: &mut impl Rng) -> Option<ClientMessage> {
        if self.game.trades_left < TRADES_PER_TURN {
            return None;
        }
        let players = self.game.players.iter();
        let others = players.filter(|player| {
            // It would be a long wait for someone who isn't there.
            player.id != self.me.id && !player.is_out && player.is_connected
        });
        let trades = others.flat_map(|partner| self.trades_with(partner));
        let (_, trade) = trades.max_by_key(|(gain, _)| *gain)?;
        let is_person = |to| (self.game.player(to)).is_some_and(|player| !player.is_computer);
        if is_person(trade.to) && !rng.random_ratio(1, PATIENCE) {
            return None;
        }
        Some(ClientMessage::OfferTrade {
            to: trade.to,
            give: trade.give,
            take: trade.take,
        })
    }

    /// Trades that are good for both, and what this player gains from them. Each
    /// is about a color that this player collects, for one that the other does
    /// or for money.
    fn trades_with(&self, partner: &PlayerSnapshot) -> Vec<(i64, Trade)> {
        let wanted = self.collectibles(self.me.id, partner.id);
        let mut offered = self.collectibles(partner.id, self.me.id);
        offered.push(vec![]);
        let pairs = wanted
            .iter()
            .flat_map(|take| offered.iter().map(move |give| (give, take)));
        let trades = pairs.filter_map(|(give, take)| {
            let items = |tiles: &Vec<usize>| TradeItems {
                tiles: tiles.clone(),
                ..TradeItems::default()
            };
            let mut trade = Trade {
                id: 0,
                from: self.me.id,
                to: partner.id,
                give: items(give),
                take: items(take),
            };
            // Money makes up for the difference, so that both gain the same.
            let mine = self.gain(&trade, self.me);
            let theirs = self.gain(&trade, partner);
            let price = (mine - theirs) / 2 / 10 * 10;
            let has = |player: &PlayerSnapshot| {
                i64::from(player.money.saturating_sub(POCKET_MONEY) / 10 * 10)
            };
            let price = price.clamp(-has(partner), has(self.me));
            let money = price.unsigned_abs() as u32;
            if price > 0 {
                trade.give.money = money;
            } else {
                trade.take.money = money;
            }
            let gain = mine - price;
            let is_worth_it = gain.min(theirs + price) >= LEAST_GAIN && !trade.give.is_empty();
            let is_good = || self.is_good_for(&trade, self.me) && self.is_good_for(&trade, partner);
            (is_worth_it && is_good()).then_some((gain, trade))
        });
        trades.collect()
    }

    /// The tiles of `owner` in every color that `collector` has a part of.
    fn collectibles(&self, collector: Uuid, owner: Uuid) -> Vec<Vec<usize>> {
        let board = &self.game.board;
        let mut colors: Vec<_> = board.iter().filter_map(Tile::group).collect();
        colors.dedup();
        let is_collected = |color: &Group| {
            let mut tiles = estate::group_tiles(board, *color);
            tiles.any(|tile| tile.owner() == Some(collector))
        };
        let tiles = colors.into_iter().filter(is_collected).map(|color| {
            let mut tiles = tiles_of(board, owner);
            tiles.retain(|&tile| board[tile].group() == Some(color));
            tiles
        });
        // Tiles with houses in their color can't change hands.
        let is_tradable = |&tile: &usize| estate::check_tradable(board, tile, owner).is_ok();
        tiles
            .filter(|tiles| !tiles.is_empty() && tiles.iter().all(is_tradable))
            .collect()
    }

    /// Whether a player should accept a trade. They have to gain something, and
    /// not much less than the other side does.
    fn is_good_for(&self, trade: &Trade, player: &PlayerSnapshot) -> bool {
        let (other, spent, earned) = if player.id == trade.from {
            (trade.to, trade.give.money, trade.take.money)
        } else {
            (trade.from, trade.take.money, trade.give.money)
        };
        let Some(other) = self.game.player(other) else {
            return false;
        };
        let (gain, others_gain) = (self.gain(trade, player), self.gain(trade, other));
        let can_afford = spent <= earned || player.money + earned >= spent + POCKET_MONEY / 2;
        gain >= 0 && 2 * gain >= others_gain && can_afford
    }

    /// How much richer a trade makes a player.
    fn gain(&self, trade: &Trade, player: &PlayerSnapshot) -> i64 {
        let (given, received) = if player.id == trade.from {
            (&trade.give, &trade.take)
        } else {
            (&trade.take, &trade.give)
        };
        let board = &self.game.board;
        let mut tiles = tiles_of(board, player.id);
        let before = worth(board, &tiles);
        tiles.retain(|tile| !given.tiles.contains(tile));
        tiles.extend(&received.tiles);
        let extras = |items: &TradeItems| {
            i64::from(items.money) + i64::from(JAIL_FINE) * i64::from(items.jail_cards)
        };
        i64::from(worth(board, &tiles)) - i64::from(before) + extras(received) - extras(given)
    }

    /// What it is worth to this player to get a tile that nobody owns.
    fn value_of(&self, position: usize) -> u32 {
        let board = &self.game.board;
        let mut tiles = tiles_of(board, self.me.id);
        let before = worth(board, &tiles);
        tiles.push(position);
        worth(board, &tiles).saturating_sub(before)
    }

    /// Whether a tile that nobody owns is the last one that someone needs for a
    /// full color. If it isn't this player, they shouldn't get it cheaply.
    fn is_key(&self, position: usize) -> bool {
        let board = &self.game.board;
        let color = board[position].group();
        let mut players = self.game.players.iter().filter(|player| !player.is_out);
        players.any(|player| {
            let mut tiles = tiles_of(board, player.id);
            tiles.push(position);
            color.is_some_and(|color| share(board, &tiles, color) == Share::All)
        })
    }

    /// Every tile where this can be done now, and for how much money.
    fn possible(&self, check: Check) -> Vec<(usize, u32)> {
        let board = &self.game.board;
        let tiles = 0..board.len();
        tiles
            .filter_map(|tile| Some((tile, check(board, tile, self.me.id).ok()?)))
            .collect()
    }

    fn is_in_full_color(&self, position: usize) -> bool {
        let board = &self.game.board;
        let color = board[position].group();
        color.is_some_and(|color| estate::owns_group(board, color, self.me.id))
    }

    /// The most that one of the others can ask for.
    fn highest_rent(&self) -> u32 {
        let board = &self.game.board;
        let is_theirs = |&tile: &usize| board[tile].owner() != Some(self.me.id);
        let tiles = (0..board.len()).filter(is_theirs);
        let rents = tiles.filter_map(|tile| Some(estate::rent(board, tile)?.amount(USUAL_ROLL)));
        rents.max().unwrap_or(0)
    }

    /// Money that isn't used to build, to be able to pay the others.
    fn savings(&self) -> u32 {
        (self.highest_rent() / 2).clamp(POCKET_MONEY, MOST_SAVINGS)
    }
}

/// The tile that brings the missing money at once with the least to spare, or
/// else the one that brings the most.
fn best_to_raise(tiles: &[(usize, u32)], missing: u32) -> Option<usize> {
    let enough = tiles.iter().filter(|(_, value)| *value >= missing);
    let best = enough.min_by_key(|(_, value)| *value);
    let best = best.or_else(|| tiles.iter().max_by_key(|(_, value)| *value));
    best.map(|(position, _)| *position)
}

fn tiles_of(board: &[Tile], player: Uuid) -> Vec<usize> {
    let is_theirs = |&tile: &usize| board[tile].owner() == Some(player);
    (0..board.len()).filter(is_theirs).collect()
}

/// How much of a color someone has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Share {
    /// A single tile, or none.
    Little,
    Most,
    All,
}

/// How much of a color these tiles are.
fn share(board: &[Tile], tiles: &[usize], color: Group) -> Share {
    let is_alike = |tile: &&usize| board[**tile].group() == Some(color);
    let count = tiles.iter().filter(is_alike).count();
    if count == estate::group_tiles(board, color).count() {
        Share::All
    } else if count > 1 {
        Share::Most
    } else {
        Share::Little
    }
}

/// What it is worth to own all these tiles. Those that belong together are worth
/// more than their price.
fn worth(board: &[Tile], tiles: &[usize]) -> u32 {
    let count = |is_alike: fn(&Tile) -> bool| {
        let alike = tiles.iter().filter(|&&tile| is_alike(&board[tile]));
        alike.count() as u32
    };
    let worth = tiles.iter().filter_map(|&position| {
        let tile = &board[position];
        let deed = tile.deed()?;
        let percent = match tile {
            Tile::Property { group, .. } => match share(board, tiles, *group) {
                Share::Little => 100,
                Share::Most => 130,
                Share::All => 250,
            },
            Tile::Railroad { .. } => 80 + 20 * count(|tile| matches!(tile, Tile::Railroad { .. })),
            _ => 60 + 20 * count(|tile| matches!(tile, Tile::Utility { .. })),
        };
        let debt = if deed.is_mortgaged {
            deed.lift_cost()
        } else {
            0
        };
        Some((deed.price * percent / 100).saturating_sub(debt))
    });
    worth.sum()
}

#[cfg(test)]
mod tests;
