use super::*;
use crate::screens::board::TokenMove;
use crate::test_client::Client;
use crate::ui::event_log::LOG_LINES;
use shared::board::HOTEL;
use shared::protocol::ClientMessage;

fn receive_event(client: &mut Client, event: GameEvent) {
    let state = client.state().game.clone().unwrap();
    let events = vec![event];
    client.receive(ServerMessage::GameUpdated { events, state });
}

#[test]
fn the_game_is_shown_as_the_server_describes_it() {
    let mut client = Client::in_game();
    assert_eq!(client.screen(), GameStateEnum::Game);
    assert_eq!(client.named("Tile_"), 40);
    assert_eq!(client.named("Player_"), 2);
    for text in ["Me", "Other", "$1234", "Your turn", "Roll (Space)"] {
        assert!(client.shows(text), "{text}");
    }
    assert!(client.has_button("Roll (Space)"));
}

#[test]
fn tokens_end_up_where_the_players_are() {
    let mut client = Client::in_game();
    client.update(|game| game.players[1].position = 7);
    let moving = |client: &mut Client| {
        let mut moves = client.app.world_mut().query::<&TokenMove>();
        moves.iter(client.app.world()).count()
    };
    // The other token moves to the middle of the tile.
    assert_eq!(moving(&mut client), 2);
    client.wait(3.0);
    assert_eq!(moving(&mut client), 0);
    let spots = token_spots(&client.state().game.as_ref().unwrap().players);
    for (token, spot) in client.state().entities.tokens.iter().zip(spots) {
        let transform = client.app.world().get::<Transform>(*token).unwrap();
        assert_eq!(transform.translation, spot);
    }
    client.update(|game| game.players[1].money = 1);
    assert_eq!(moving(&mut client), 0);
}

#[test]
fn rolling_is_only_possible_when_the_server_waits_for_it() {
    let mut client = Client::in_game();
    let other = client.other;
    client.update(|game| game.phase = Phase::AwaitingBuyDecision);
    assert!(!client.has_button("Roll (Space)"));
    client.update(|game| {
        game.phase = Phase::AwaitingRoll;
        game.current_player = other;
    });
    assert!(!client.has_button("Roll (Space)"));
    assert!(client.shows("Other's turn"));
    assert!(!client.shows("Roll (Space)"));
}

#[test]
fn the_offer_to_buy_follows_the_phase() {
    let mut client = Client::in_game();
    let other = client.other;
    client.update(|game| {
        game.players[0].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    assert!(client.shows("Buy Boardwalk?"));
    assert!(client.shows("It costs $400. You have $1234."));
    assert!(client.shows("Buy (B)"));
    // For example because the time ran out.
    client.update(|game| {
        game.phase = Phase::AwaitingRoll;
        game.current_player = other;
    });
    assert!(!client.shows("Buy (B)"));
    client.update(|game| {
        game.players[1].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    assert!(client.shows("Thinking about buying Boardwalk"));
    assert!(!client.shows("Buy (B)"), "someone else's decision");
}

#[test]
fn owner_markers_follow_the_owner() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    client.update(|game| {
        game.board[1].set_owner(Some(me));
        game.board[3].set_owner(Some(me));
    });
    assert_eq!(client.named("OwnershipMarker"), 2);
    let marker = |client: &Client| client.state().entities.owner_markers[1].unwrap();
    // The marker takes the place of the price.
    let is_price_shown = |client: &Client, tile: usize| {
        let price = client.state().entities.tiles[tile].price.unwrap();
        client.app.world().get::<Visibility>(price) != Some(&Visibility::Hidden)
    };
    let (mark, before) = marker(&client);
    assert_eq!(mark.seat, 0);
    assert!(!is_price_shown(&client, 3));
    client.update(|game| {
        game.board[1].set_owner(Some(other));
        game.board[3].set_owner(None);
    });
    assert_eq!(client.named("OwnershipMarker"), 1);
    let (mark, after) = marker(&client);
    assert_eq!(mark.seat, 1);
    assert_ne!(before, after);
    assert!(!is_price_shown(&client, 1));
    assert!(is_price_shown(&client, 3));
}

#[test]
fn the_scoreboard_shows_who_is_a_computer() {
    let mut client = Client::in_game();
    assert!(!client.shows("computer"));
    client.update(|game| game.players[1].is_computer = true);
    assert!(client.shows("Other") && client.shows("computer"));
    // It stays there, whatever else happens to them.
    client.update(|game| game.players[1].jail_turns = 2);
    assert!(client.shows("in jail") && client.shows("computer"));
}

#[test]
fn the_scoreboard_shows_who_is_in_jail_or_gone() {
    let mut client = Client::in_game();
    assert!(client.shows("you"));
    client.update(|game| game.players[0].jail_turns = 3);
    assert!(client.shows("in jail"));
    client.update(|game| game.players[0].jail_turns = 0);
    assert!(!client.shows("in jail"));
    client.update(|game| game.players[1].is_connected = false);
    assert!(client.shows("offline"));
    client.update(|game| game.players[1].is_out = true);
    assert!(client.shows("out"));
}

#[test]
fn the_log_keeps_the_latest_events() {
    let mut client = Client::in_game();
    let player = client.other;
    for amount in 0..=LOG_LINES as u32 {
        receive_event(&mut client, GameEvent::TaxPaid { player, amount });
    }
    assert_eq!(client.state().log.len(), LOG_LINES);
    assert!(!client.shows("Other paid $0 tax"));
    assert!(client.shows("Other paid $1 tax"));
    assert!(client.shows(&format!("Other paid ${LOG_LINES} tax")));
}

#[test]
fn the_same_roll_twice_is_noticed() {
    let mut client = Client::in_game();
    let (player, dice) = (client.me, (2, 5));
    for rolls in 1..=2 {
        receive_event(&mut client, GameEvent::DiceRolled { player, dice });
        assert_eq!(client.state().last_dice, Some(dice));
        assert_eq!(client.state().rolls, rolls);
    }
}

#[test]
fn a_rematch_replaces_the_finished_game() {
    let mut client = Client::in_game();
    let winner = client.other;
    client.update(|game| {
        game.board[1].set_owner(Some(winner));
        game.phase = Phase::Over { winner };
    });
    assert!(client.shows("Other wins!"));
    assert!(!client.shows("Leave"), "there is a button for the menu");
    client.click("Rematch");
    assert_eq!(client.sent(), [ClientMessage::Rematch]);
    let (ready, players) = (1, 2);
    client.receive(ServerMessage::RematchStatus { ready, players });
    assert!(client.shows("1 of 2 players want a rematch"));

    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    assert!(!client.shows("Other wins!"));
    assert_eq!(client.named("Tile_"), 40);
    assert_eq!(client.named("Player_"), 2);
    assert_eq!(client.named("OwnershipMarker"), 0);
    assert!(client.has_button("Roll (Space)"));
}

#[test]
fn there_is_no_rematch_without_the_others() {
    let mut client = Client::in_game();
    let winner = client.me;
    client.update(|game| game.phase = Phase::Over { winner });
    assert!(client.shows("You win!"));
    let (ready, players) = (0, 1);
    client.receive(ServerMessage::RematchStatus { ready, players });
    assert!(client.shows("The other players have left"));
    assert!(!client.shows("Rematch"));
    client.click("Menu");
    assert_eq!(client.sent(), [ClientMessage::LeaveGame]);
}

#[test]
fn leaving_goes_back_to_an_empty_menu() {
    let mut client = Client::in_game();
    client.receive(ServerMessage::GameLeft);
    assert_eq!(client.screen(), GameStateEnum::Menu);
    for name in ["Board", "Tile_", "Player_", "Scoreboard", "Hud"] {
        assert_eq!(client.named(name), 0);
    }
    assert!(client.state().game.is_none());
    assert_eq!(client.state().id, client.me);
}

#[test]
fn the_game_goes_on_after_reconnecting_to_it() {
    let mut client = Client::in_game();
    client.network(NetworkEvent::Disconnected);
    assert!(!client.has_button("Roll (Space)"));
    assert!(client.state().game.is_some());
    assert!(client.shows("The connection was lost. Trying to get back..."));
    client.network(NetworkEvent::Connected);
    client.welcome(client.me);
    let state = client.snapshot();
    client.receive(ServerMessage::GameJoined { state });
    assert_eq!(client.screen(), GameStateEnum::Game);
    assert_eq!(client.named("Tile_"), 40);
    assert!(client.has_button("Roll (Space)"));
}

#[test]
fn a_game_that_is_gone_after_reconnecting_is_left() {
    let mut client = Client::in_game();
    client.network(NetworkEvent::Disconnected);
    client.network(NetworkEvent::Connected);
    let id = Uuid::new_v4();
    client.welcome(id);
    assert_eq!(client.screen(), GameStateEnum::Menu);
    assert!(client.state().game.is_none());
    assert_eq!(client.state().id, id);
}

#[test]
fn failed_attempts_to_connect_are_only_mentioned_once() {
    let mut client = Client::new();
    for _ in 0..3 {
        client.network(NetworkEvent::Disconnected);
    }
    let texts = client.texts();
    let offline = texts.iter().filter(|text| text.contains("retrying"));
    assert_eq!(offline.count(), 1);
}

#[test]
fn houses_and_hotels_are_shown_on_the_board() {
    let mut client = Client::in_game();
    let me = client.me;
    client.update(|game| {
        game.board[1].set_owner(Some(me));
        game.board[3].set_owner(Some(me));
        game.board[1].set_houses(4);
        game.board[3].set_houses(3);
    });
    assert_eq!((client.named("House"), client.named("Hotel")), (7, 0));
    client.update(|game| game.board[1].set_houses(HOTEL));
    assert_eq!((client.named("House"), client.named("Hotel")), (3, 1));
    client.update(|game| {
        game.board[1].set_houses(0);
        game.board[3].set_houses(0);
    });
    assert_eq!((client.named("House"), client.named("Hotel")), (0, 0));
    assert_eq!(client.named("OwnershipMarker"), 2);
}

#[test]
fn a_mortgage_changes_the_owner_marker() {
    let mut client = Client::in_game();
    let me = client.me;
    client.update(|game| game.board[5].set_owner(Some(me)));
    let is_mortgaged = |client: &Client| {
        let marker = client.state().entities.owner_markers[5];
        marker.unwrap().0.is_mortgaged
    };
    assert!(!is_mortgaged(&client));
    client.update(|game| game.board[5].deed_mut().unwrap().is_mortgaged = true);
    assert!(is_mortgaged(&client));
    assert_eq!(client.named("OwnershipMarker"), 1);
}

#[test]
fn a_drawn_card_stays_until_the_next_roll() {
    let mut client = Client::in_game();
    let player = client.other;
    let text = "Your savings pay off. Receive $150.";
    let card = GameEvent::CardDrawn {
        player,
        deck: CardDeck::CommunityChest,
        text: text.to_owned(),
    };
    receive_event(&mut client, card);
    assert!(client.shows(text));
    assert!(client.shows("Community Chest, drawn by Other"));
    client.update(|game| game.players[1].money += 150);
    assert!(client.shows(text));
    let dice = (2, 5);
    receive_event(&mut client, GameEvent::DiceRolled { player, dice });
    assert!(!client.shows(text));
}

#[test]
fn the_clock_starts_over_when_there_is_more_time() {
    let mut client = Client::in_game();
    let turn_length = |client: &Client| client.state().turn_length.as_secs();
    assert_eq!(turn_length(&client), 60);
    client.update(|game| game.time_left_ms = 20_000);
    assert_eq!(turn_length(&client), 60, "the same clock, later");
    client.update(|game| game.time_left_ms = 30_000);
    assert_eq!(turn_length(&client), 30);
}
