//! Private games with computer players.

use super::server_state_tests::{limits, Player, World};
use crate::computer::decide;
use shared::protocol::{ClientMessage, GameEvent, GameSnapshot, Phase, ServerMessage, TradeItems};
use std::time::Duration;
use uuid::Uuid;

const TICK: Duration = Duration::from_millis(250);

/// A game of these people and computer players that just started, with nothing
/// left to read. The first one is the host.
fn start<const N: usize>(world: &World, computers: usize) -> ([Player; N], GameSnapshot) {
    let (host, code) = world.host("Person");
    let mut host = Some(host);
    let mut people =
        std::array::from_fn(|_| (host.take()).unwrap_or_else(|| world.guest("Person", &code)));
    for _ in 0..computers {
        world.send(&people[0], ClientMessage::AddComputer);
    }
    world.send(&people[0], ClientMessage::StartRoom);
    let state = people.each_mut().map(Player::state)[0].clone();
    (people, state)
}

/// What one person sees of a game.
struct Seen {
    state: GameSnapshot,
    events: Vec<GameEvent>,
    /// How many are ready, out of how many, once the game is over.
    rematch: Option<(usize, usize)>,
}

impl Seen {
    fn new(state: GameSnapshot) -> Self {
        Seen {
            state,
            events: vec![],
            rematch: None,
        }
    }

    /// Reads everything new. Nothing may have been refused.
    fn update(&mut self, player: &mut Player) {
        for message in player.read() {
            match message {
                ServerMessage::GameJoined { state } => self.state = state,
                ServerMessage::GameUpdated { events, state } => {
                    self.events.extend(events);
                    self.state = state;
                }
                ServerMessage::RematchStatus { ready, players } => {
                    self.rematch = Some((ready, players));
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    fn is_over(&self) -> bool {
        matches!(self.state.phase, Phase::Over { .. })
    }

    /// Whoever is a computer player.
    fn computers(&self) -> Vec<Uuid> {
        let players = self.state.players.iter();
        let computers = players.filter(|player| player.is_computer);
        computers.map(|player| player.id).collect()
    }
}

/// Lets time pass until the condition holds. The person does what `play` says.
fn play_until(
    world: &mut World,
    player: &mut Player,
    seen: &mut Seen,
    play: impl Fn(&GameSnapshot, Uuid) -> Option<ClientMessage>,
    is_done: impl Fn(&Seen) -> bool,
) {
    for _ in 0..200_000 {
        if is_done(seen) {
            return;
        }
        if let Some(message) = play(&seen.state, player.client.id) {
            world.send(player, message);
        } else {
            world.wait(TICK);
        }
        seen.update(player);
    }
    panic!("it never happened, in {:?}", seen.state);
}

/// Someone who never touches the game.
fn sleep(_: &GameSnapshot, _: Uuid) -> Option<ClientMessage> {
    None
}

/// Someone who plays as well as the computer.
fn play_well(game: &GameSnapshot, me: Uuid) -> Option<ClientMessage> {
    decide(game, me, &mut rand::rng())
}

/// Someone who wants to be done soon.
fn play_fast(game: &GameSnapshot, me: Uuid) -> Option<ClientMessage> {
    match (&game.phase, &game.trade) {
        (Phase::Auction { passed, bidder, .. }, _) => {
            let is_asked = !passed.contains(&me) && *bidder != Some(me);
            is_asked.then_some(ClientMessage::PassAuction)
        }
        (_, Some(trade)) if trade.to == me => Some(ClientMessage::AnswerTrade {
            id: trade.id,
            accept: false,
        }),
        _ if game.current_player != me => None,
        (Phase::AwaitingRoll, _) => Some(ClientMessage::Roll),
        (Phase::AwaitingBuyDecision, _) => Some(ClientMessage::Decline),
        _ => None,
    }
}

#[test]
fn a_game_of_one_person_against_the_computer_always_ends() {
    for computers in 1..=5 {
        for play in [sleep, play_well] {
            let mut world = World::new();
            let ([mut ann], state) = start(&world, computers);
            let me = ann.client.id;
            let mut seen = Seen::new(state);
            play_until(&mut world, &mut ann, &mut seen, play, Seen::is_over);

            let Phase::Over { winner } = seen.state.phase else {
                unreachable!()
            };
            let is_out = |id| seen.state.player(id).unwrap().is_out;
            assert!(!is_out(winner));
            // Either everyone else is bankrupt, or the person is.
            let computers = seen.computers();
            let have_all_lost = computers.iter().all(|&computer| is_out(computer));
            assert!(is_out(me) != have_all_lost);
            // The server never has to help them out.
            for event in &seen.events {
                if let GameEvent::TurnTimedOut { player } = event {
                    assert_eq!(*player, me);
                }
            }
            assert_eq!(world.state.counts(), (0, 1), "there can be a rematch");
        }
    }
}

#[test]
fn the_computer_waits_a_moment_before_everything_it_does() {
    for _ in 0..20 {
        let mut world = World::new();
        let ([mut ann], state) = start(&world, 1);
        let mut seen = Seen::new(state);
        let bolt = seen.computers()[0];
        let is_their_turn = |seen: &Seen| {
            seen.state.current_player == bolt && seen.state.phase == Phase::AwaitingRoll
        };
        play_until(&mut world, &mut ann, &mut seen, play_fast, is_their_turn);
        let count = seen.events.len();
        let last = Duration::from_millis(1);
        let mut steps = 0;
        while is_their_turn(&seen) {
            // Such as paying to leave jail, before they roll.
            steps += 1;
            world.wait(limits().computer - last);
            assert_eq!(ann.read(), []);
            world.wait(last);
            seen.update(&mut ann);
            assert!(steps < 10);
        }
        assert!(seen.events.len() > count);
    }
}

#[test]
fn a_shaky_connection_does_not_hold_the_computer_up() {
    let mut world = World::new();
    let ([mut ann], state) = start(&world, 2);
    let mut seen = Seen::new(state);
    let is_their_turn = |seen: &Seen| seen.computers().contains(&seen.state.current_player);
    play_until(&mut world, &mut ann, &mut seen, play_fast, is_their_turn);
    let mut waited = Duration::ZERO;
    loop {
        world.disconnect(&ann);
        ann = world.connect_with("Ann", Some(ann.client.token));
        ann.read();
        world.wait(TICK);
        waited += TICK;
        if !ann.read().is_empty() {
            break;
        }
        assert!(waited < limits().computer * 3, "they never do anything");
    }
}

#[test]
fn bids_of_the_computer_follow_each_other_faster() {
    let mut world = World::new();
    let ([mut ann], state) = start(&world, 2);
    let mut seen = Seen::new(state);
    let is_auction = |seen: &Seen| {
        let is_open = matches!(&seen.state.phase, Phase::Auction { bidder: None, passed, .. }
            if passed.is_empty());
        is_open && seen.state.current_player == seen.state.players[0].id
    };
    play_until(&mut world, &mut ann, &mut seen, play_fast, is_auction);
    let mut bids = 0;
    seen.events.clear();
    while matches!(seen.state.phase, Phase::Auction { .. }) {
        world.wait(limits().computer_bid);
        seen.update(&mut ann);
        bids += 1;
        assert!(bids < 100);
    }
    let bidders = seen.events.iter().filter_map(|event| match event {
        GameEvent::BidPlaced { player, .. } => Some(*player),
        _ => None,
    });
    let bidders: Vec<_> = bidders.collect();
    // Both of them want it, and nobody bids twice in a row.
    assert!(bidders.len() > 2, "{bidders:?}");
    assert!(bidders.windows(2).all(|pair| pair[0] != pair[1]));
    let is_sold = |event: &GameEvent| matches!(event, GameEvent::AuctionWon { .. });
    assert!(seen.events.iter().any(is_sold));
}

#[test]
fn the_computer_answers_trades() {
    let mut world = World::new();
    let ([mut ann], state) = start(&world, 1);
    let mut seen = Seen::new(state);
    let bolt = seen.computers()[0];
    for (give, accept) in [(110, true), (90, false)] {
        let is_my_turn = |seen: &Seen| {
            let is_mine = seen.state.current_player != bolt;
            is_mine && seen.state.phase == Phase::AwaitingRoll && seen.state.trade.is_none()
        };
        play_until(&mut world, &mut ann, &mut seen, play_fast, is_my_turn);
        let money = |money| TradeItems {
            money,
            ..TradeItems::default()
        };
        world.send(
            &ann,
            ClientMessage::OfferTrade {
                to: bolt,
                give: money(give),
                take: money(100),
            },
        );
        seen.update(&mut ann);
        seen.events.clear();
        world.wait(limits().computer);
        seen.update(&mut ann);
        let is_expected = match &seen.events[..] {
            [GameEvent::TradeDone { .. }] => accept,
            [GameEvent::TradeDeclined { .. }] => !accept,
            other => panic!("expected an answer, got {other:?}"),
        };
        assert!(is_expected, "${give} for $100");
    }
}

/// The computer rarely asks, so this waits for it over many games.
#[test]
fn people_get_enough_time_for_an_offer_of_the_computer() {
    for _ in 0..200 {
        let mut world = World::new();
        let ([mut ann], state) = start(&world, 3);
        let mut seen = Seen::new(state);
        // Buys everything, to have something that the others want.
        let play = |game: &GameSnapshot, me| match play_fast(game, me) {
            Some(ClientMessage::Decline) => {
                let player = game.player(me)?;
                let price = game.board[player.position].price()?;
                Some(if player.money >= price {
                    ClientMessage::Buy
                } else {
                    ClientMessage::Decline
                })
            }
            Some(ClientMessage::AnswerTrade { .. }) => None,
            other => other,
        };
        let me = ann.client.id;
        let is_asked = |seen: &Seen| {
            let trade = seen.state.trade.as_ref();
            trade.is_some_and(|trade| trade.to == me)
        };
        play_until(&mut world, &mut ann, &mut seen, play, |seen| {
            is_asked(seen) || seen.is_over()
        });
        if !is_asked(&seen) {
            continue;
        }
        let time = limits().trade;
        assert_eq!(seen.state.time_left_ms, time.as_millis() as u64);
        world.wait(time - Duration::from_millis(1));
        assert_eq!(ann.read(), []);
        seen.events.clear();
        world.wait(Duration::from_millis(1));
        seen.update(&mut ann);
        assert!(matches!(
            seen.events[..],
            [GameEvent::TradeWithdrawn { .. }]
        ));
        // Then they go on by themselves.
        world.wait(limits().computer);
        seen.update(&mut ann);
        assert!(seen.events.len() > 1);
        let is_late = |event: &GameEvent| matches!(event, GameEvent::TurnTimedOut { .. });
        assert!(!seen.events.iter().any(is_late));
        return;
    }
    panic!("the computer never offered a trade");
}

/// Plays until all these people are bankrupt.
fn go_bankrupt(world: &mut World, people: &mut [(&mut Player, &mut Seen)]) {
    let is_out = |player: &Player, seen: &Seen| {
        let player = seen.state.player(player.client.id);
        player.is_some_and(|player| player.is_out)
    };
    for _ in 0..100_000 {
        for (player, seen) in people.iter_mut() {
            seen.update(player);
            if !is_out(player, seen) {
                // They buy nothing, so there is nothing to sell either.
                world.make_broke(player);
                if let Some(message) = play_fast(&seen.state, player.client.id) {
                    world.send(player, message);
                }
            }
            seen.update(player);
        }
        if people.iter().all(|(player, seen)| is_out(player, seen)) {
            return;
        }
        world.wait(TICK);
    }
    panic!("still not bankrupt");
}

#[test]
fn the_game_ends_when_the_last_person_is_out() {
    let mut world = World::new();
    let ([mut ann, bob], state) = start(&world, 3);
    let mut seen = Seen::new(state);
    go_bankrupt(&mut world, &mut [(&mut ann, &mut seen)]);
    assert!(!seen.is_over(), "the other one plays on");

    seen.events.clear();
    world.send(&bob, ClientMessage::LeaveGame);
    seen.update(&mut ann);
    let Some(GameEvent::GameOver { winner }) = seen.events.last() else {
        panic!("the game goes on after {:?}", seen.events);
    };
    // The richest one wins.
    let wealth = |id: Uuid| {
        let player = seen.state.player(id).unwrap();
        player.money + shared::estate::raisable(&seen.state.board, id)
    };
    let left = seen.computers().into_iter();
    let most = left.map(wealth).max();
    assert_eq!(Some(wealth(*winner)), most);
    assert!(seen.computers().contains(winner));
    assert_eq!(world.state.counts(), (0, 1), "Ann may want a rematch");
    world.send(&ann, ClientMessage::LeaveGame);
    assert_eq!(world.state.counts(), (0, 0));
}

#[test]
fn a_game_without_people_is_dropped() {
    let mut world = World::new();
    let ([ann], _) = start(&world, 5);
    world.send(&ann, ClientMessage::LeaveGame);
    assert_eq!(world.state.counts(), (0, 0));

    // Losing the connection is not the end yet: the others play on.
    let ([bob], state) = start(&world, 2);
    world.disconnect(&bob);
    for _ in 0..10 {
        world.wait(limits().computer);
    }
    assert_eq!(world.state.counts(), (0, 1));
    let mut bob = world.connect_with("Bob", Some(bob.client.token));
    let back = bob.state();
    let ids = |state: &GameSnapshot| state.players.iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(ids(&back), ids(&state));
    world.disconnect(&bob);
    world.wait(limits().reconnect);
    assert_eq!(world.state.counts(), (0, 0));
}

#[test]
fn the_computer_is_always_ready_for_a_rematch() {
    let mut world = World::new();
    let ([mut ann, mut bob], state) = start(&world, 2);
    let ids: Vec<_> = state.players.iter().map(|player| player.id).collect();
    let mut seen = Seen::new(state);
    let mut same = Seen::new(seen.state.clone());
    let people = &mut [(&mut ann, &mut seen), (&mut bob, &mut same)];
    go_bankrupt(&mut world, people);
    seen.update(&mut ann);
    assert!(seen.is_over());
    assert_eq!(seen.rematch, Some((2, 4)));

    world.send(&ann, ClientMessage::Rematch);
    seen.update(&mut ann);
    assert_eq!(seen.rematch, Some((3, 4)));
    assert!(seen.is_over(), "Bob has not decided yet");
    world.send(&bob, ClientMessage::Rematch);
    seen.update(&mut ann);
    assert!(!seen.is_over());
    let players = &seen.state.players;
    assert!(players.iter().all(|player| !player.is_out));
    assert_eq!(players.iter().map(|p| p.id).collect::<Vec<_>>(), ids);
    assert_eq!(seen.computers(), ids[2..]);
    // And they really play.
    seen.events.clear();
    let is_playing = |seen: &Seen| {
        let is_theirs = |event: &GameEvent| matches!(event, GameEvent::DiceRolled { player, .. } if *player == ids[2]);
        seen.events.iter().any(is_theirs)
    };
    play_until(&mut world, &mut ann, &mut seen, sleep, is_playing);
}

#[test]
fn a_rematch_needs_only_one_person() {
    let mut world = World::new();
    let ([mut ann, bob], state) = start(&world, 1);
    let mut seen = Seen::new(state);
    go_bankrupt(&mut world, &mut [(&mut ann, &mut seen)]);
    world.send(&bob, ClientMessage::LeaveGame);
    seen.update(&mut ann);
    assert_eq!(seen.rematch, Some((1, 2)));
    world.send(&ann, ClientMessage::Rematch);
    seen.update(&mut ann);
    assert!(!seen.is_over());
    assert_eq!(seen.state.players.len(), 2);
}
