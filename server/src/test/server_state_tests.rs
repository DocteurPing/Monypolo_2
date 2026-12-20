use crate::server_state::{Client, ServerState};
use shared::action::{Action, PlayerAction, PlayerIdentifyData};
use std::collections::HashSet;
use tokio::sync::mpsc::Receiver;
use uuid::Uuid;

fn join(state: &ServerState, name: &str) -> (Uuid, Receiver<String>) {
    let (client, messages) = Client::new(name.to_owned());
    let id = client.id;
    state.join(client);
    (id, messages)
}

fn received(messages: &mut Receiver<String>) -> Vec<PlayerAction> {
    std::iter::from_fn(|| messages.try_recv().ok())
        .map(|line| serde_json::from_str(&line).unwrap())
        .collect()
}

/// Whose turn it is, according to the last turn message.
fn turn(messages: &[PlayerAction]) -> Uuid {
    let last = messages
        .iter()
        .rfind(|m| matches!(m.action_type, Action::PlayerTurn));
    last.unwrap().data.as_ref().unwrap().parse().unwrap()
}

#[test]
fn a_game_starts_when_enough_players_have_joined() {
    let state = ServerState::default();
    let (a, mut to_a) = join(&state, "Ann");
    assert_eq!(state.counts(), (1, 0));
    assert!(received(&mut to_a).is_empty());

    let (b, mut to_b) = join(&state, "Bob");
    assert_eq!(state.counts(), (0, 1));
    for messages in [received(&mut to_a), received(&mut to_b)] {
        assert!(matches!(messages[0].action_type, Action::GameStart));
        let players: Vec<PlayerIdentifyData> =
            serde_json::from_str(messages[0].data.as_ref().unwrap()).unwrap();
        let players: Vec<_> = players.iter().map(|p| (p.id, p.name.as_str())).collect();
        assert_eq!(players, [(a, "Ann"), (b, "Bob")]);
        assert!([a, b].contains(&turn(&messages)));
    }
}

#[test]
fn every_pair_of_players_gets_a_game_however_fast_they_join() {
    let state = ServerState::default();
    let _connections: Vec<_> = (0..9).map(|_| join(&state, "Player")).collect();
    assert_eq!(state.counts(), (1, 4));
}

#[test]
fn either_player_can_start() {
    let mut seats = HashSet::new();
    for _ in 0..200 {
        let state = ServerState::default();
        let (a, mut to_a) = join(&state, "Ann");
        let _b = join(&state, "Bob");
        seats.insert(turn(&received(&mut to_a)) == a);
    }
    assert_eq!(seats.len(), 2);
}

#[test]
fn a_player_leaving_the_queue_is_not_matched() {
    let state = ServerState::default();
    let (a, _to_a) = join(&state, "Ann");
    state.disconnect(a);
    let _b = join(&state, "Bob");
    assert_eq!(state.counts(), (1, 0));
}

#[test]
fn leaving_ends_a_two_player_game_whoever_has_the_turn() {
    // The starting player is random: cover both cases.
    for _ in 0..50 {
        let state = ServerState::default();
        let (a, _to_a) = join(&state, "Ann");
        let (b, mut to_b) = join(&state, "Bob");
        state.disconnect(a);
        let messages = received(&mut to_b);
        let last = messages.last().unwrap();
        assert!(matches!(last.action_type, Action::GameOver));
        assert_eq!(last.data, Some(b.to_string()));
        assert_eq!(state.counts(), (0, 0));

        // The winner can still send messages and leave.
        state.handle_action(b, &Action::Roll);
        state.disconnect(b);
    }
}

#[test]
fn games_do_not_affect_each_other() {
    let state = ServerState::default();
    let (a, _to_a) = join(&state, "Ann");
    let _b = join(&state, "Bob");
    let (c, mut to_c) = join(&state, "Cid");
    let (d, _to_d) = join(&state, "Dee");
    state.disconnect(a);

    let current = turn(&received(&mut to_c));
    assert!([c, d].contains(&current));
    state.handle_action(current, &Action::Roll);
    let messages = received(&mut to_c);
    assert!(matches!(messages[0].action_type, Action::Roll));
    assert_eq!(state.counts(), (0, 1));
}

#[test]
fn refused_actions_are_not_broadcast() {
    let state = ServerState::default();
    let (a, mut to_a) = join(&state, "Ann");
    let (b, _to_b) = join(&state, "Bob");
    let current = turn(&received(&mut to_a));
    let other = if current == a { b } else { a };
    state.handle_action(other, &Action::Roll);
    state.handle_action(current, &Action::BuyProperty);
    state.handle_action(current, &Action::GameOver);
    assert!(received(&mut to_a).is_empty());
}
