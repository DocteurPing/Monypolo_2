use super::*;
use crate::communication::NetworkEvent;
use crate::screens::GameStateEnum;
use crate::test_client::Client;
use bevy::input::keyboard::Key;
use shared::protocol::{
    CardDeck, Phase, RoomPlayer, RoomSnapshot, ServerMessage, Trade, TradeItems,
};
use uuid::Uuid;

const ALL: [Sound; 11] = [
    Sound::Dice,
    Sound::Bid,
    Sound::Buy,
    Sound::Build,
    Sound::Card,
    Sound::Pay,
    Sound::Receive,
    Sound::Jail,
    Sound::MyTurn,
    Sound::TradeOffer,
    Sound::Win,
];

/// What is being played.
fn playing(client: &mut Client) -> Option<String> {
    let world = client.app.world_mut();
    let mut playing = world.query_filtered::<&Name, With<Playing>>();
    let names: Vec<_> = playing.iter(world).map(Name::to_string).collect();
    assert!(names.len() < 2, "at the same time: {names:?}");
    names.into_iter().next()
}

/// Everything that is played from now on, in order, until it is quiet.
fn heard(client: &mut Client) -> Vec<Sound> {
    let mut heard: Vec<Sound> = vec![];
    for _ in 0..200 {
        let Some(name) = playing(client) else {
            return heard;
        };
        let is_it = |sound: &Sound| name == format!("Sound_{sound:?}");
        let sound = ALL.into_iter().find(is_it).unwrap();
        if heard.last() != Some(&sound) {
            heard.push(sound);
        }
        client.wait(0.05);
    }
    panic!("it never gets quiet: {heard:?}");
}

/// Joins a new game from the menu, in which this player or the other one starts.
fn join_game(client: &mut Client, is_first: bool) {
    client.click("Join game");
    let mut state = client.snapshot();
    if !is_first {
        state.current_player = client.other;
    }
    client.receive(ServerMessage::GameJoined { state });
}

fn receive(client: &mut Client, events: Vec<GameEvent>) {
    let state = client.state().game.clone().unwrap();
    client.receive(ServerMessage::GameUpdated { events, state });
}

fn sounds_of(client: &mut Client, events: Vec<GameEvent>) -> Vec<Sound> {
    receive(client, events);
    heard(client)
}

fn rolled(player: Uuid, dice: (u8, u8)) -> GameEvent {
    GameEvent::DiceRolled { player, dice }
}

fn card(player: Uuid) -> GameEvent {
    GameEvent::CardDrawn {
        player,
        deck: CardDeck::Chance,
        text: "A card".to_owned(),
    }
}

fn trade(from: Uuid, to: Uuid, give: u32, take: u32) -> Trade {
    let items = |money| TradeItems {
        money,
        tiles: vec![1],
        ..default()
    };
    Trade {
        id: 1,
        from,
        to,
        give: items(give),
        take: items(take),
    }
}

fn press_mute(client: &mut Client) {
    client.press(KeyCode::KeyV, Key::Character("v".into()));
}

#[test]
fn everyone_hears_what_happens_on_the_board() {
    let mut client = Client::in_game();
    let position = 1;
    for player in [client.me, client.other] {
        let amount = 60;
        let bought = GameEvent::PropertyBought { player, position };
        let won = GameEvent::AuctionWon {
            player,
            position,
            amount,
        };
        let built = GameEvent::HouseBuilt {
            player,
            position,
            houses: 1,
            cost: 50,
        };
        for (event, sound) in [
            (rolled(player, (1, 2)), Sound::Dice),
            (bought, Sound::Buy),
            (GameEvent::BidPlaced { player, amount }, Sound::Bid),
            (won, Sound::Buy),
            (built, Sound::Build),
            (card(player), Sound::Card),
            (GameEvent::SentToJail { player }, Sound::Jail),
        ] {
            assert_eq!(sounds_of(&mut client, vec![event.clone()]), [sound]);
        }
    }
}

#[test]
fn players_only_hear_their_own_money() {
    let mut client = Client::in_game();
    let (me, other, third) = (client.me, client.other, Uuid::new_v4());
    let amount = 50;
    let rent = |player, owner| GameEvent::RentPaid {
        player,
        owner,
        amount,
    };
    let gift = |player, to| GameEvent::GiftPaid { player, to, amount };
    let done = |trade| GameEvent::TradeDone { trade };
    let (pay, receive) = (Some(Sound::Pay), Some(Sound::Receive));
    for (event, sound) in [
        (rent(me, other), pay),
        (rent(other, me), receive),
        (rent(other, third), None),
        (gift(me, other), pay),
        (gift(other, me), receive),
        (gift(third, other), None),
        (GameEvent::TaxPaid { player: me, amount }, pay),
        (GameEvent::GoMoneyReceived { player: me, amount }, receive),
        (done(trade(me, other, 100, 0)), pay),
        (done(trade(me, other, 10, 20)), receive),
        (done(trade(other, me, 100, 0)), receive),
        (done(trade(other, me, 10, 20)), pay),
        (done(trade(other, me, 20, 20)), None),
        (done(trade(other, third, 100, 0)), None),
    ] {
        let sounds = sounds_of(&mut client, vec![event.clone()]);
        assert_eq!(sounds, Vec::from_iter(sound), "{event:?}");
    }
    let player = other;
    for event in [
        GameEvent::TaxPaid { player, amount },
        GameEvent::FinePaid { player, amount },
        GameEvent::PrizeReceived { player, amount },
        GameEvent::GoMoneyReceived { player, amount },
    ] {
        assert_eq!(sounds_of(&mut client, vec![event.clone()]), [], "{event:?}");
    }
}

#[test]
fn players_are_called_when_it_is_their_turn_or_they_get_an_offer() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    for (event, sounds) in [
        (GameEvent::TurnStarted { player: me }, vec![Sound::MyTurn]),
        (GameEvent::TurnStarted { player: other }, vec![]),
        (GameEvent::GameOver { winner: me }, vec![Sound::Win]),
        (GameEvent::GameOver { winner: other }, vec![]),
    ] {
        assert_eq!(sounds_of(&mut client, vec![event.clone()]), sounds);
    }
    let offered = |trade| vec![GameEvent::TradeOffered { trade }];
    let to_me = sounds_of(&mut client, offered(trade(other, me, 0, 0)));
    assert_eq!(to_me, [Sound::TradeOffer]);
    assert_eq!(sounds_of(&mut client, offered(trade(me, other, 0, 0))), []);
}

#[test]
fn an_update_plays_its_two_most_important_sounds() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    let amount = 50;
    let rent = |player, owner| GameEvent::RentPaid {
        player,
        owner,
        amount,
    };
    let turn = |player| GameEvent::TurnStarted { player };
    let jail = GameEvent::SentToJail { player: me };
    let prize = GameEvent::PrizeReceived { player: me, amount };
    for (events, sounds) in [
        (
            vec![rolled(me, (1, 2)), rent(me, other), turn(other)],
            [Sound::Dice, Sound::Pay],
        ),
        (
            vec![rolled(other, (1, 2)), rent(other, me), turn(me)],
            [Sound::Receive, Sound::MyTurn],
        ),
        (
            vec![rolled(other, (1, 2)), card(other), turn(me)],
            [Sound::Card, Sound::MyTurn],
        ),
        (
            vec![rolled(me, (1, 2)), card(me), jail, turn(other)],
            [Sound::Card, Sound::Jail],
        ),
        (
            vec![prize.clone(), rolled(me, (1, 2)), prize],
            [Sound::Receive, Sound::Dice],
        ),
    ] {
        assert_eq!(sounds_of(&mut client, events.clone()), sounds, "{events:?}");
    }
}

#[test]
fn updates_that_follow_quickly_do_not_pile_up() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    receive(&mut client, vec![GameEvent::TurnStarted { player: me }]);
    for amount in 1..20 {
        let player = other;
        receive(&mut client, vec![GameEvent::BidPlaced { player, amount }]);
    }
    let offer = trade(other, me, 0, 0);
    let sent_to_jail = GameEvent::SentToJail { player: other };
    receive(&mut client, vec![GameEvent::TradeOffered { trade: offer }]);
    receive(&mut client, vec![rolled(other, (1, 2)), sent_to_jail]);
    let sounds = heard(&mut client);
    assert!(sounds.len() <= 3, "{sounds:?}");
    assert!(sounds.contains(&Sound::TradeOffer), "{sounds:?}");
}

#[test]
fn a_double_does_not_start_a_new_turn() {
    let mut client = Client::in_game();
    let me = client.me;
    let turn = GameEvent::TurnStarted { player: me };
    let events = vec![rolled(me, (3, 3)), turn.clone()];
    assert_eq!(sounds_of(&mut client, events), [Sound::Dice]);
    let events = vec![rolled(client.other, (3, 3)), turn];
    assert_eq!(sounds_of(&mut client, events), [Sound::Dice, Sound::MyTurn]);
}

#[test]
fn whoever_starts_a_new_game_is_called() {
    let mut client = Client::new();
    join_game(&mut client, true);
    assert_eq!(heard(&mut client), [Sound::MyTurn]);

    let winner = client.other;
    client.update(|game| game.phase = Phase::Over { winner });
    let rematch = client.snapshot();
    client.receive(ServerMessage::GameJoined { state: rematch });
    assert_eq!(heard(&mut client), [Sound::MyTurn]);

    let mut client = Client::new();
    join_game(&mut client, false);
    assert_eq!(heard(&mut client), []);
}

#[test]
fn a_private_game_calls_whoever_starts() {
    let mut client = Client::new();
    let player = |id, name: &str| RoomPlayer {
        id,
        name: name.to_owned(),
    };
    let room = RoomSnapshot {
        code: "K7QMX".to_owned(),
        players: vec![player(client.other, "Other"), player(client.me, "Me")],
    };
    client.receive(ServerMessage::RoomStatus { room });
    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    assert_eq!(heard(&mut client), [Sound::MyTurn]);
}

#[test]
fn coming_back_to_a_game_from_the_menu_is_quiet() {
    let mut client = Client::new();
    let state = client.snapshot();
    assert_eq!(state.current_player, client.me);
    client.receive(ServerMessage::GameJoined { state });
    let player = client.me;
    let events = vec![GameEvent::PlayerReconnected { player }];
    assert_eq!(sounds_of(&mut client, events), []);
}

#[test]
fn a_game_that_was_joined_again_is_quiet() {
    let mut client = Client::in_game();
    let me = client.me;
    client.network(NetworkEvent::Disconnected);
    client.network(NetworkEvent::Connected);
    client.welcome(me);
    // It is this player's turn, but not since now.
    let state = client.state().game.clone().unwrap();
    assert_eq!(state.current_player, me);
    client.receive(ServerMessage::GameJoined { state });
    assert_eq!(heard(&mut client), []);
    let events = vec![GameEvent::PlayerReconnected { player: me }];
    assert_eq!(sounds_of(&mut client, events), []);
    // What happens after that is new.
    let events = vec![rolled(me, (1, 2))];
    assert_eq!(sounds_of(&mut client, events), [Sound::Dice]);
}

#[test]
fn what_was_waiting_is_dropped_when_the_game_is_joined_again() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    let turn = GameEvent::TurnStarted { player: me };
    receive(&mut client, vec![rolled(other, (1, 2)), turn]);
    let state = client.state().game.clone().unwrap();
    client.receive(ServerMessage::GameJoined { state });
    // Only the one that had started already.
    assert_eq!(heard(&mut client), [Sound::Dice]);
}

#[test]
fn the_sound_is_turned_off_and_on_with_a_key_or_the_button() {
    let mut client = Client::in_game();
    let me = client.me;
    let events = vec![rolled(me, (1, 2)), GameEvent::SentToJail { player: me }];
    assert!(client.shows("Mute (V)"));
    press_mute(&mut client);
    assert!(client.shows("Unmute (V)"));
    assert_eq!(sounds_of(&mut client, events.clone()), []);
    client.click("Mute");
    assert!(client.shows("Mute (V)"));
    assert_eq!(heard(&mut client), [], "that was before");
    let sounds = sounds_of(&mut client, events);
    assert_eq!(sounds, [Sound::Dice, Sound::Jail]);
    assert_eq!(client.sent(), [], "the others don't need to know");
    assert!(!client.state().is_waiting);
}

#[test]
fn muting_stops_what_is_played() {
    let mut client = Client::in_game();
    let me = client.me;
    let events = vec![rolled(me, (1, 2)), GameEvent::SentToJail { player: me }];
    receive(&mut client, events);
    assert!(playing(&mut client).is_some());
    press_mute(&mut client);
    assert_eq!(playing(&mut client), None);
    press_mute(&mut client);
    assert_eq!(playing(&mut client), None);
}

#[test]
fn it_stays_muted_from_the_menu_to_the_next_game() {
    let mut client = Client::nameless();
    assert!(client.shows("Mute"));
    client.click("Mute");
    client.sign_in();
    assert!(client.shows("Unmute"));
    // This is part of a code.
    press_mute(&mut client);
    assert!(client.shows("Unmute"));

    for _ in 0..2 {
        join_game(&mut client, true);
        assert!(client.shows("Unmute (V)"));
        assert_eq!(heard(&mut client), []);
        client.receive(ServerMessage::GameLeft);
        assert_eq!(client.screen(), GameStateEnum::Menu);
        assert!(client.shows("Unmute"));
    }
}

#[test]
fn every_sound_is_short_and_quiet() {
    for sound in ALL {
        let tone = sound.tone();
        let seconds = tone.seconds();
        let most = if sound == Sound::Win { 1.5 } else { 0.8 };
        assert!((0.1..most).contains(&seconds), "{sound:?}: {seconds} s");
        let volume = tone.loudest();
        assert!((0.05..0.4).contains(&volume), "{sound:?}: {volume}");
    }
}

/// Plays every sound the way the game does, to listen to them. `SOUNDS=dice,win`
/// only plays those with these words in their name:
///
/// ```bash
/// cargo test -p client listen -- --ignored --nocapture
/// ```
#[test]
#[ignore = "needs speakers, and someone who listens"]
fn listen_to_the_sounds() {
    let wanted = std::env::var("SOUNDS").unwrap_or_default().to_lowercase();
    let mut client = Client::with_sound();
    for sound in ALL {
        let name = format!("{sound:?}");
        if !wanted
            .split(',')
            .any(|word| name.to_lowercase().contains(word))
        {
            continue;
        }
        let mut state = client.app.world_mut().resource_mut::<GamesState>();
        state.sounds.add(sound);
        client.wait(0.05);
        let world = client.app.world_mut();
        let mut played = world.query_filtered::<(), (With<Playing>, With<AudioSink>)>();
        let is_played = played.iter(world).next().is_some();
        let problem = if is_played { "" } else { " (no audio device)" };
        println!("{name}{problem}");
        while playing(&mut client).is_some() {
            std::thread::sleep(std::time::Duration::from_millis(50));
            client.wait(0.05);
        }
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
}
