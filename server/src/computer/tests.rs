use super::*;
use crate::rules::{Decks, Game};
use crate::session::perform;
use rand::{rngs::StdRng, SeedableRng};
use shared::maps::map1::MAP1;
use shared::protocol::GameEvent;
use std::collections::HashSet;

const ORANGE: [usize; 3] = [16, 18, 19];
const BROWN: [usize; 2] = [1, 3];
const READING_RAILROAD: usize = 5;
const BOARDWALK: usize = 39;

/// The others in the order of their seats, after a person in the first one.
fn snapshot(players: &[Uuid]) -> GameSnapshot {
    let player = |(seat, &id)| PlayerSnapshot {
        id,
        name: format!("Player {seat}"),
        is_computer: seat > 0,
        money: 1000,
        position: 0,
        jail_turns: 0,
        jail_cards: 0,
        is_out: false,
        is_connected: true,
    };
    GameSnapshot {
        players: players.iter().enumerate().map(player).collect(),
        board: MAP1.clone(),
        current_player: players[1],
        phase: Phase::AwaitingRoll,
        trade: None,
        trades_left: TRADES_PER_TURN,
        time_left_ms: 60_000,
    }
}

/// A game with a person and two computer players. It is the turn of the first
/// computer player.
fn game() -> (GameSnapshot, [Uuid; 3]) {
    let ids = std::array::from_fn(|_| Uuid::new_v4());
    (snapshot(&ids), ids)
}

fn own(game: &mut GameSnapshot, owner: Uuid, tiles: &[usize]) {
    for &tile in tiles {
        game.board[tile].set_owner(Some(owner));
    }
}

fn mortgage(game: &mut GameSnapshot, tile: usize) {
    game.board[tile].deed_mut().unwrap().is_mortgaged = true;
}

fn seeded(seed: u64) -> StdRng {
    StdRng::seed_from_u64(seed)
}

fn decision(game: &GameSnapshot, player: Uuid) -> Option<ClientMessage> {
    decide(game, player, &mut seeded(1))
}

fn auction(position: usize, bid: u32, bidder: Option<Uuid>) -> Phase {
    let passed = vec![];
    Phase::Auction {
        position,
        bid,
        bidder,
        passed,
    }
}

fn trade(from: Uuid, to: Uuid, give: (u32, &[usize]), take: (u32, &[usize])) -> Trade {
    let items = |(money, tiles): (u32, &[usize])| TradeItems {
        money,
        tiles: tiles.to_vec(),
        jail_cards: 0,
    };
    Trade {
        id: 7,
        from,
        to,
        give: items(give),
        take: items(take),
    }
}

/// Whether a computer player accepts a trade from the person.
fn accepts(game: &GameSnapshot, offer: Trade) -> bool {
    let (from, to) = (offer.from, offer.to);
    let game = GameSnapshot {
        current_player: from,
        trade: Some(offer),
        ..game.clone()
    };
    match decision(&game, to) {
        Some(ClientMessage::AnswerTrade { id: 7, accept }) => accept,
        other => panic!("expected an answer, got {other:?}"),
    }
}

#[test]
fn names_are_different_and_so_are_their_initials() {
    let initials: HashSet<_> = NAMES.iter().map(|name| name.chars().next()).collect();
    assert_eq!(initials.len(), NAMES.len());
    assert_eq!(free_name(&[]), NAMES[0]);
    assert_eq!(free_name(&["Ann", NAMES[1], NAMES[0]]), NAMES[2]);
    // One person and four computer players leave a single seat.
    let taken = [NAMES[4], NAMES[0], NAMES[1], NAMES[2], NAMES[3]];
    assert_eq!(free_name(&taken), NAMES[5]);
}

#[test]
fn they_only_act_when_the_game_waits_for_them() {
    let (mut game, [person, bolt, chip]) = game();
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Roll));
    assert_eq!(decision(&game, chip), None);
    assert_eq!(decision(&game, Uuid::new_v4()), None);

    // In an auction, everyone is asked but the highest bidder.
    game.phase = auction(ORANGE[0], 10, Some(bolt));
    assert_eq!(decision(&game, bolt), None);
    assert!(decision(&game, chip).is_some());
    if let Phase::Auction { passed, .. } = &mut game.phase {
        passed.push(chip);
    }
    assert_eq!(decision(&game, chip), None);

    game.phase = Phase::Over { winner: person };
    assert_eq!(decision(&game, bolt), None);
    game.phase = Phase::AwaitingRoll;
    game.players[1].is_out = true;
    assert_eq!(decision(&game, bolt), None);
}

#[test]
fn they_buy_what_they_can_afford() {
    let (mut game, [_, bolt, _]) = game();
    game.phase = Phase::AwaitingBuyDecision;
    game.players[1].position = ORANGE[0]; // For $180.
    for (money, expected) in [
        (1000, ClientMessage::Buy),
        (230, ClientMessage::Buy),
        // It would leave them with nothing to pay rent with.
        (200, ClientMessage::Decline),
        (100, ClientMessage::Decline),
    ] {
        game.players[1].money = money;
        assert_eq!(decision(&game, bolt), Some(expected), "${money}");
    }
}

#[test]
fn a_full_color_is_worth_a_mortgage() {
    let (mut game, [person, bolt, _]) = game();
    own(&mut game, bolt, &[ORANGE[1], ORANGE[2], READING_RAILROAD]);
    game.phase = Phase::AwaitingBuyDecision;
    game.players[1].position = ORANGE[0];
    game.players[1].money = 180;
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Buy));
    game.players[1].money = 100;
    let position = READING_RAILROAD;
    let raise = ClientMessage::Mortgage { position };
    assert_eq!(decision(&game, bolt), Some(raise));
    // Not if it still isn't enough after that. The other orange tiles don't
    // count: nothing can be built on a color with a mortgage.
    game.players[1].money = 70;
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Decline));
    // It is also worth it to keep someone else from getting there.
    own(&mut game, person, &[ORANGE[1], ORANGE[2]]);
    game.players[1].money = 100;
    let raise = ClientMessage::Mortgage { position };
    assert_eq!(decision(&game, bolt), Some(raise));
}

/// The highest bid of a computer player who always has to outbid someone.
fn highest_bid(game: &mut GameSnapshot, position: usize, player: Uuid, rival: Uuid) -> u32 {
    let mut highest = 0;
    loop {
        // The rival goes up by as little as possible.
        let bid = if highest == 0 { 0 } else { highest + MIN_RAISE };
        game.phase = auction(position, bid, (bid > 0).then_some(rival));
        match decision(game, player) {
            Some(ClientMessage::Bid { amount }) => {
                assert!(amount >= bid + MIN_RAISE);
                assert!(amount <= game.player(player).unwrap().money);
                highest = amount;
            }
            Some(ClientMessage::PassAuction) => return highest,
            other => panic!("expected a bid, got {other:?}"),
        }
    }
}

#[test]
fn bids_have_a_sensible_limit() {
    let (mut game, [person, bolt, chip]) = game();
    let price = 180;
    let bid = |game: &mut GameSnapshot| highest_bid(game, ORANGE[0], bolt, person);
    let usual = bid(&mut game);
    assert!((price - 20..=price).contains(&usual), "{usual}");

    // They keep some money to play on with.
    game.players[1].money = 150;
    assert!(bid(&mut game) <= 50);
    game.players[1].money = 5;
    assert_eq!(bid(&mut game), 0);

    // The last tile of a color is worth much more, also if someone else would
    // get it.
    game.players[1].money = 1000;
    own(&mut game, chip, &ORANGE[1..]);
    let to_block = bid(&mut game);
    assert!(to_block > price && to_block < 2 * price, "{to_block}");
    own(&mut game, bolt, &ORANGE[1..]);
    let to_complete = bid(&mut game);
    assert!(to_complete > to_block, "{to_complete}");
}

#[test]
fn the_last_tile_of_a_color_counts_for_more_in_a_trade() {
    let (mut game, [person, bolt, _]) = game();
    own(&mut game, person, &[ORANGE[0], BROWN[0]]);
    own(&mut game, bolt, &[BROWN[1], READING_RAILROAD]);
    let sale = |tile, money| trade(person, bolt, (money, &[]), (0, &[tile]));
    // Something that nobody collects goes for its price.
    assert!(accepts(&game, sale(READING_RAILROAD, 200)));
    assert!(!accepts(&game, sale(READING_RAILROAD, 190)));
    // This one would complete a color for the person.
    assert!(!accepts(&game, sale(BROWN[1], 60)));
    assert!(!accepts(&game, sale(BROWN[1], 80)));
    assert!(accepts(&game, sale(BROWN[1], 200)));

    // The other way around, they pay more to complete one themselves.
    let purchase = |tile, money| trade(person, bolt, (0, &[tile]), (money, &[]));
    assert!(!accepts(&game, purchase(ORANGE[0], 200)));
    own(&mut game, bolt, &ORANGE[1..]);
    assert!(accepts(&game, purchase(ORANGE[0], 300)));
    assert!(!accepts(&game, purchase(ORANGE[0], 990)));
}

#[test]
fn trades_have_to_be_fair_and_affordable() {
    let (mut game, [person, bolt, _]) = game();
    own(&mut game, person, &[ORANGE[0], BROWN[0]]);
    own(&mut game, bolt, &[ORANGE[1], ORANGE[2], BROWN[1]]);
    let swap = trade(person, bolt, (0, &[ORANGE[0]]), (0, &[BROWN[1]]));
    assert!(accepts(&game, swap.clone()), "both get a full color");
    // A mortgage has to be paid back by the new owner.
    let tile = trade(person, bolt, (0, &[ORANGE[0]]), (170, &[]));
    own(&mut game, person, &ORANGE);
    assert!(accepts(&game, tile.clone()));
    mortgage(&mut game, ORANGE[0]);
    assert!(!accepts(&game, tile));

    // A good price is no use to someone who can't pay the next rent.
    let bargain = trade(person, bolt, (0, &[BROWN[0]]), (60, &[]));
    assert!(accepts(&game, bargain.clone()));
    game.players[1].money = 80;
    assert!(!accepts(&game, bargain));

    let card = |money| {
        let mut trade = trade(person, bolt, (0, &[]), (money, &[]));
        trade.give.jail_cards = 1;
        trade
    };
    game.players[1].money = 1000;
    assert!(accepts(&game, card(JAIL_FINE)));
    assert!(!accepts(&game, card(JAIL_FINE + 10)));
}

#[test]
fn they_offer_trades_that_both_sides_like() {
    let (mut game, [person, bolt, chip]) = game();
    own(&mut game, bolt, &[ORANGE[0], ORANGE[1], BROWN[0]]);
    own(&mut game, chip, &[ORANGE[2], BROWN[1]]);
    let offer = |game: &GameSnapshot, seed| match decide(game, bolt, &mut seeded(seed))? {
        ClientMessage::OfferTrade { to, give, take } => Some((to, give, take)),
        _ => None,
    };
    let (to, give, take) = offer(&game, 1).expect("no trade offered");
    assert_eq!((to, &give.tiles[..]), (chip, &BROWN[..1]));
    assert_eq!(take.tiles, ORANGE[2..]);
    let trade = |to, give, take| Trade {
        id: 7,
        from: bolt,
        to,
        give,
        take,
    };
    assert!(accepts(&game, trade(to, give, take)));

    // While it is open they wait, and there is only one per turn.
    game.trade = Some(self::trade(bolt, chip, (10, &[]), (0, &[ORANGE[2]])));
    assert_eq!(decision(&game, bolt), Some(ClientMessage::WithdrawTrade));
    game.trade = None;
    game.trades_left -= 1;
    assert_eq!(offer(&game, 1), None);

    // People are not asked every time.
    game.trades_left = TRADES_PER_TURN;
    own(&mut game, person, &[ORANGE[2], BROWN[1]]);
    let offers: Vec<_> = (0..100).filter_map(|seed| offer(&game, seed)).collect();
    assert!((10..50).contains(&offers.len()), "{}", offers.len());
    assert!(offers.iter().all(|(to, ..)| *to == person));
    game.players[0].is_connected = false;
    assert!((0..100).all(|seed| offer(&game, seed).is_none()));
    game.players[0].is_connected = true;
    // Houses can't change hands.
    own(&mut game, person, &ORANGE);
    own(&mut game, bolt, &BROWN[..1]);
    own(&mut game, person, &BROWN[1..]);
    game.board[BROWN[1]].set_houses(1);
    assert!((0..100).all(|seed| offer(&game, seed).is_none()));
}

#[test]
fn they_build_evenly_and_keep_some_money() {
    let (mut game, [person, bolt, _]) = game();
    own(&mut game, bolt, &ORANGE);
    let mut built = vec![];
    while let Some(ClientMessage::Build { position }) = decision(&game, bolt) {
        let cost = estate::build_cost(&game.board, position, bolt).expect("not allowed");
        game.players[1].money -= cost;
        let houses = game.board[position].houses() + 1;
        game.board[position].set_houses(houses);
        built.push(position);
    }
    assert_eq!(built.len(), 9, "$100 each out of $1000");
    assert_eq!(game.players[1].money, POCKET_MONEY);
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Roll));

    // They keep more once there are high rents to pay.
    own(&mut game, person, &[37, BOARDWALK]);
    game.board[37].set_houses(HOTEL);
    game.board[BOARDWALK].set_houses(HOTEL);
    game.players[1].money = 500;
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Roll));
    game.players[1].money = 600;
    assert!(matches!(
        decision(&game, bolt),
        Some(ClientMessage::Build { .. })
    ));
}

#[test]
fn mortgages_are_paid_back_when_it_is_useful() {
    let (mut game, [_, bolt, _]) = game();
    own(&mut game, bolt, &ORANGE);
    own(&mut game, bolt, &[READING_RAILROAD]);
    mortgage(&mut game, ORANGE[1]);
    mortgage(&mut game, READING_RAILROAD);
    let lift = |position| Some(ClientMessage::LiftMortgage { position });
    game.players[1].money = 250;
    assert_eq!(decision(&game, bolt), lift(ORANGE[1]), "to build again");
    own(&mut game, bolt, &[ORANGE[1]]);
    game.board[ORANGE[1]].deed_mut().unwrap().is_mortgaged = false;
    for tile in ORANGE {
        game.board[tile].set_houses(HOTEL);
    }
    game.players[1].money = 400;
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Roll));
    game.players[1].money = 600;
    assert_eq!(decision(&game, bolt), lift(READING_RAILROAD));
}

#[test]
fn debts_are_paid_with_what_is_missed_the_least() {
    let (mut game, [_, bolt, _]) = game();
    own(&mut game, bolt, &ORANGE);
    own(&mut game, bolt, &BROWN);
    own(&mut game, bolt, &[READING_RAILROAD, 12]); // For $100 and $75.
    game.board[BROWN[0]].set_houses(1);
    game.board[BROWN[1]].set_houses(2);
    game.players[1].money = 20;
    let owe = |game: &mut GameSnapshot, amount| {
        let creditor = None;
        game.phase = Phase::AwaitingPayment { amount, creditor };
        decision(game, bolt).expect("nothing to raise")
    };
    let mortgage_of = |position| ClientMessage::Mortgage { position };
    // One tile that is enough is better than a lot of them.
    assert_eq!(owe(&mut game, 90), mortgage_of(12));
    assert_eq!(owe(&mut game, 100), mortgage_of(READING_RAILROAD));
    assert_eq!(owe(&mut game, 300), mortgage_of(READING_RAILROAD));
    mortgage(&mut game, READING_RAILROAD);
    mortgage(&mut game, 12);
    // Then a color without houses, and the houses at last.
    assert_eq!(owe(&mut game, 100), mortgage_of(ORANGE[0]));
    for tile in ORANGE {
        mortgage(&mut game, tile);
    }
    let position = BROWN[1];
    assert_eq!(owe(&mut game, 100), ClientMessage::SellHouse { position });
}

#[test]
fn they_leave_jail_while_there_is_something_to_buy() {
    let (mut game, [person, bolt, _]) = game();
    game.players[1].jail_turns = 3;
    assert_eq!(decision(&game, bolt), Some(ClientMessage::PayJailFine));
    game.players[1].jail_cards = 1;
    assert_eq!(decision(&game, bolt), Some(ClientMessage::UseJailCard));
    // It is safer inside while someone has a hotel.
    own(&mut game, person, &[37, BOARDWALK]);
    game.board[BOARDWALK].set_houses(HOTEL);
    assert_eq!(decision(&game, bolt), Some(ClientMessage::Roll));
    // That is no reason to stop building.
    own(&mut game, bolt, &ORANGE);
    let decided = decision(&game, bolt);
    assert!(matches!(decided, Some(ClientMessage::Build { .. })));
    let (mut poor, [_, bolt, _]) = self::game();
    poor.players[1].jail_turns = 3;
    poor.players[1].money = 60;
    assert_eq!(decision(&poor, bolt), Some(ClientMessage::Roll));
}

/// Shows a game the way the server does, with a person in the first seat.
fn state_of(game: &Game) -> GameSnapshot {
    let ids: Vec<_> = game.players().iter().map(|player| player.id).collect();
    let mut state = snapshot(&ids);
    for (shown, player) in state.players.iter_mut().zip(game.players()) {
        shown.money = player.money;
        shown.position = player.position;
        shown.jail_turns = player.jail_turns;
        shown.jail_cards = player.jail_cards.len() as u8;
        shown.is_out = player.is_out;
    }
    state.board = game.board().to_vec();
    state.current_player = game.current_player();
    state.phase = game.phase().clone();
    state.trade = game.trade().cloned();
    state.trades_left = game.trades_left();
    state
}

/// Plays until a single player is left, or the person is out. If they are not
/// `active`, the server plays for the person. Everything that is done has to be
/// allowed.
fn play_to_the_end(seed: u64, count: usize, is_active: bool) -> Vec<GameEvent> {
    let mut rng = seeded(seed);
    let ids: Vec<_> = (0..count).map(|_| Uuid::new_v4()).collect();
    let decks = Decks::shuffled(&mut rng);
    let mut game = Game::new(&ids, MAP1.clone(), decks, rng.random_range(0..count));
    let mut events = vec![];
    for _ in 0..5000 {
        if game.is_over() || game.players()[0].is_out {
            return events;
        }
        let state = state_of(&game);
        // Whoever offered a trade has to wait for the answer first.
        let current = ids.iter().position(|id| *id == state.current_player);
        let after = current.unwrap() + 1;
        let mut order = ids[after..].iter().chain(&ids[..after]);
        let next = order.find_map(|&id| {
            let is_asleep = id == ids[0] && !is_active;
            let message = decide(&state, id, &mut rng).filter(|_| !is_asleep);
            Some((id, message?))
        });
        let dice = (rng.random_range(1..=6), rng.random_range(1..=6));
        let played = match &next {
            Some((id, ClientMessage::Roll)) => game.roll(*id, dice),
            Some((id, message)) => perform(&mut game, *id, message.clone()),
            None => game.time_out(dice),
        };
        events.extend(played.unwrap_or_else(|reason| {
            panic!("seed {seed}: {reason:?} because of {next:?} in {state:?}")
        }));
    }
    panic!("seed {seed}: the game never ends");
}

#[test]
fn their_games_follow_the_rules_and_always_end() {
    let mut happened = HashSet::new();
    let games: u64 = 40;
    for seed in 0..games {
        let count = 2 + seed as usize % 5;
        let events = play_to_the_end(seed, count, seed % 3 > 0);
        let name = |event| format!("{event:?}").split(' ').next().map(str::to_owned);
        happened.extend(events.iter().filter_map(name));
    }
    // Otherwise the games were not about much.
    for event in [
        "PropertyBought",
        "AuctionWon",
        "HouseBuilt",
        "TradeDone",
        "TileMortgaged",
        "HousesSold",
        "MortgageLifted",
        "JailCardUsed",
        "PaymentDue",
        "WentBankrupt",
    ] {
        assert!(happened.contains(event), "{event} never happened");
    }
}
