//! Random games, to find what no other test thought of.

use super::*;
use rand::{rngs::StdRng, Rng, SeedableRng};
use shared::board::HOTEL;
use shared::maps::map1::MAP1;
use shared::protocol::{TradeItems, MIN_RAISE};
use std::collections::HashMap;

/// Follows a game from its events alone, the way a client could.
struct Spectator {
    money: HashMap<Uuid, u32>,
    positions: HashMap<Uuid, usize>,
    owners: HashMap<usize, Uuid>,
}

impl Spectator {
    fn follow(&mut self, events: &[GameEvent]) {
        for event in events {
            match event {
                GameEvent::Moved { player, position } => {
                    self.positions.insert(*player, *position);
                }
                GameEvent::SentToJail { player } => {
                    let jail = MAP1.iter().position(|t| matches!(t, Tile::Jail));
                    self.positions.insert(*player, jail.unwrap());
                }
                GameEvent::PropertyBought { player, position } => {
                    self.spend(player, MAP1[*position].price().unwrap());
                    self.owners.insert(*position, *player);
                }
                GameEvent::AuctionWon {
                    player,
                    position,
                    amount,
                } => {
                    self.spend(player, *amount);
                    self.owners.insert(*position, *player);
                }
                GameEvent::GoMoneyReceived { player, amount }
                | GameEvent::PrizeReceived { player, amount }
                | GameEvent::HousesSold { player, amount, .. }
                | GameEvent::TileMortgaged { player, amount, .. } => self.earn(player, *amount),
                GameEvent::TaxPaid { player, amount }
                | GameEvent::FinePaid { player, amount }
                | GameEvent::HouseBuilt {
                    player,
                    cost: amount,
                    ..
                }
                | GameEvent::MortgageLifted {
                    player,
                    cost: amount,
                    ..
                } => self.spend(player, *amount),
                GameEvent::RentPaid {
                    player,
                    owner: to,
                    amount,
                }
                | GameEvent::GiftPaid { player, to, amount } => {
                    self.spend(player, *amount);
                    self.earn(to, *amount);
                }
                GameEvent::TradeDone { trade } => {
                    for (from, to, items) in [
                        (trade.from, trade.to, &trade.give),
                        (trade.to, trade.from, &trade.take),
                    ] {
                        self.spend(&from, items.money);
                        self.earn(&to, items.money);
                        self.owners
                            .extend(items.tiles.iter().map(|&tile| (tile, to)));
                    }
                }
                GameEvent::WentBankrupt { player, creditor } => {
                    self.money.insert(*player, 0);
                    match creditor {
                        Some(heir) => {
                            let owners = self.owners.values_mut();
                            owners.filter(|o| *o == player).for_each(|o| *o = *heir);
                        }
                        None => self.owners.retain(|_, owner| owner != player),
                    }
                }
                GameEvent::PlayerLeft { player } => {
                    self.money.insert(*player, 0);
                    self.owners.retain(|_, owner| owner != player);
                }
                _ => {}
            }
        }
    }

    fn earn(&mut self, player: &Uuid, amount: u32) {
        *self.money.get_mut(player).unwrap() += amount;
    }

    fn spend(&mut self, player: &Uuid, amount: u32) {
        let money = self.money.get_mut(player).unwrap();
        *money = money.checked_sub(amount).expect("balance went negative");
    }
}

fn random_items(game: &Game, player: &Player, rng: &mut StdRng) -> TradeItems {
    let own = (0..game.board.len()).filter(|&i| game.board[i].owner() == Some(player.id));
    TradeItems {
        money: rng.random_range(0..=player.money / 4),
        tiles: own.filter(|_| rng.random_ratio(1, 4)).collect(),
        jail_cards: rng.random_range(0..=player.jail_cards.len() as u8),
    }
}

/// A random position where this is possible right now, if there is any.
fn find(
    game: &Game,
    rng: &mut StdRng,
    action: fn(&[Tile], usize, Uuid) -> Result<u32, Rejection>,
) -> usize {
    let player = game.current_player();
    let is_possible = |&position: &usize| action(&game.board, position, player).is_ok();
    let possible: Vec<usize> = (0..game.board.len()).filter(is_possible).collect();
    // Some tries should fail.
    if possible.is_empty() || rng.random_ratio(1, 10) {
        return rng.random_range(0..game.board.len() + 1);
    }
    possible[rng.random_range(0..possible.len())]
}

/// Something that could be tried before going on. It may be refused.
fn try_something(game: &mut Game, rng: &mut StdRng) -> Result<Vec<GameEvent>, Rejection> {
    if let Some(trade) = game.trade.clone().filter(|_| rng.random_ratio(1, 4)) {
        return game.answer_trade(trade.to, trade.id, rng.random());
    }
    let player = game.current_player();
    match rng.random_range(0..40) {
        0..=29 => game.build(player, find(game, rng, estate::build_cost)),
        30 => game.sell_house(player, find(game, rng, estate::house_value)),
        31 => game.mortgage(player, find(game, rng, estate::mortgage_value)),
        32..=35 => game.lift_mortgage(player, find(game, rng, estate::lift_cost)),
        36 => game.use_jail_card(player),
        37 => game.pay_jail_fine(player),
        _ => {
            let to = rng.random_range(0..game.players.len());
            let give = random_items(game, game.current(), rng);
            let take = random_items(game, &game.players[to], rng);
            game.offer_trade(player, game.players[to].id, give, take)
        }
    }
}

fn play_on(game: &mut Game, rng: &mut StdRng) -> Vec<GameEvent> {
    let player = game.current_player();
    let dice = (rng.random_range(1..=6), rng.random_range(1..=6));
    match game.phase.clone() {
        _ if rng.random_ratio(1, 20) => game.time_out(dice).unwrap(),
        Phase::AwaitingRoll => game.roll(player, dice).unwrap(),
        Phase::AwaitingBuyDecision if rng.random_ratio(4, 5) => game
            .buy(player)
            .unwrap_or_else(|_| game.decline(player).unwrap()),
        Phase::AwaitingBuyDecision => game.decline(player).unwrap(),
        Phase::AwaitingPayment { .. } => game.time_out(dice).unwrap(),
        Phase::Auction { bid, .. } => {
            let bidder = game.players[rng.random_range(0..game.players.len())].id;
            let amount = bid + MIN_RAISE + rng.random_range(0..50);
            let played = if rng.random_ratio(2, 3) {
                game.bid(bidder, amount)
            } else {
                game.pass_auction(bidder)
            };
            played.unwrap_or_default()
        }
        Phase::Over { .. } => vec![],
    }
}

fn check(game: &Game, spectator: &Spectator) {
    for player in &game.players {
        assert_eq!(spectator.money[&player.id], player.money);
        assert_eq!(spectator.positions[&player.id], player.position);
        if player.is_out {
            assert!(game.board.iter().all(|t| t.owner() != Some(player.id)));
            assert!(player.jail_cards.is_empty());
        }
    }
    for (position, tile) in game.board.iter().enumerate() {
        assert_eq!(spectator.owners.get(&position).copied(), tile.owner());
        assert!(tile.houses() <= HOTEL);
        if let (Some(group), 1..) = (tile.group(), tile.houses()) {
            assert!(estate::owns_group(
                &game.board,
                group,
                tile.owner().unwrap()
            ));
            for other in estate::group_tiles(&game.board, group) {
                assert!(!other.is_mortgaged());
                assert!(other.houses().abs_diff(tile.houses()) <= 1);
            }
        }
    }
    let kept: usize = game.players.iter().map(|p| p.jail_cards.len()).sum();
    let decks = game.decks.chance.len() + game.decks.community_chest.len();
    assert_eq!(decks + kept, 32, "no card gets lost");
    let is_waiting = matches!(game.phase, Phase::AwaitingPayment { .. });
    assert_eq!(game.bill.is_some(), is_waiting, "{:?}", game.phase);
    if let Some(trade) = &game.trade {
        assert!(!game.is_over());
        assert_eq!(game.check_trade(trade), Ok(()), "it can be accepted");
    }
    let is_auction = matches!(game.phase, Phase::Auction { .. });
    assert!(game.is_over() || is_auction || !game.current().is_out);
}

/// How many random games to play. More of them take longer, but find more.
fn game_count() -> u64 {
    let count = std::env::var("RANDOM_GAMES");
    count.map_or(100, |count| {
        count.parse().expect("RANDOM_GAMES is no number")
    })
}

#[test]
fn random_games_never_break_and_can_be_followed_from_their_events() {
    let mut finished = 0;
    for seed in 0..game_count() {
        let mut rng = StdRng::seed_from_u64(seed);
        let ids: Vec<Uuid> = (0..rng.random_range(2..=6))
            .map(|_| Uuid::new_v4())
            .collect();
        let decks = Decks::shuffled(&mut rng);
        let first = rng.random_range(0..ids.len());
        let mut game = Game::new(&ids, MAP1.clone(), decks, first);
        let mut spectator = Spectator {
            money: ids.iter().map(|&id| (id, STARTING_MONEY)).collect(),
            positions: ids.iter().map(|&id| (id, 0)).collect(),
            owners: HashMap::new(),
        };

        for _ in 0..6000 {
            if game.is_over() {
                break;
            }
            let events = if rng.random_ratio(1, 3000) {
                game.leave(ids[rng.random_range(0..ids.len())])
            } else if rng.random_ratio(1, 2) {
                let before = game.clone();
                try_something(&mut game, &mut rng).unwrap_or_else(|_| {
                    assert_eq!(game, before, "refused but changed");
                    vec![]
                })
            } else {
                play_on(&mut game, &mut rng)
            };
            spectator.follow(&events);
            check(&game, &spectator);
        }
        finished += usize::from(game.is_over());
    }
    let most = game_count() as usize * 3 / 4;
    assert!(finished > most, "only {finished} games reached an end");
}
