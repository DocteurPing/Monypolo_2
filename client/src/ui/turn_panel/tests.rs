use super::*;
use crate::communication::NetworkEvent;
use crate::test_client::Client;
use shared::protocol::{GameEvent, ServerMessage, Trade, TradeItems};

/// What the panel says in a game that was changed like this.
fn panel(change: impl FnOnce(&mut GameSnapshot)) -> (String, String) {
    let mut client = Client::in_game();
    client.update(change);
    said(&client)
}

fn said(client: &Client) -> (String, String) {
    let state = client.state();
    (headline(state).unwrap(), detail(state).unwrap())
}

/// The second player has the turn.
fn their_turn(game: &mut GameSnapshot) {
    game.current_player = game.players[1].id;
}

fn auction(game: &mut GameSnapshot, bid: u32, bidder: Option<usize>, passed: &[usize]) {
    let ids: Vec<_> = game.players.iter().map(|player| player.id).collect();
    game.phase = Phase::Auction {
        position: 39,
        bid,
        bidder: bidder.map(|seat| ids[seat]),
        passed: passed.iter().map(|&seat| ids[seat]).collect(),
    };
}

fn offer(game: &mut GameSnapshot, from: usize, to: usize) {
    game.current_player = game.players[from].id;
    game.trade = Some(Trade {
        id: 1,
        from: game.players[from].id,
        to: game.players[to].id,
        give: TradeItems::default(),
        take: TradeItems::default(),
    });
}

fn assert_says((headline, detail): (String, String), expected: (&str, &str)) {
    assert_eq!((headline.as_str(), detail.as_str()), expected);
}

#[test]
fn the_panel_tells_what_to_do_on_the_own_turn() {
    assert_says(panel(|_| {}), ("Your turn", "Roll the dice"));
    let in_jail = |turns| panel(|game| game.players[0].jail_turns = turns);
    assert_says(
        in_jail(3),
        ("Your turn", "You are in jail. Roll a double to get out."),
    );
    assert_says(
        in_jail(1),
        (
            "Your turn",
            "Your last try in jail: without a double you pay $50",
        ),
    );
    let buying = |money| {
        panel(|game| {
            game.phase = Phase::AwaitingBuyDecision;
            game.players[0].position = 39;
            game.players[0].money = money;
        })
    };
    assert_says(
        buying(400),
        ("Buy Boardwalk?", "It costs $400. You have $400."),
    );
    assert_says(
        buying(399),
        (
            "Buy Boardwalk?",
            "It costs $400, but you have $399. Click your tiles to raise money.",
        ),
    );
    let owing = |to_bank: bool| {
        panel(|game| {
            let creditor = (!to_bank).then_some(game.players[1].id);
            let amount = 70;
            game.players[0].money = 10;
            game.phase = Phase::AwaitingPayment { amount, creditor };
        })
    };
    let how = "You have $10. Click your tiles to mortgage them or sell houses.";
    assert_says(owing(true), ("You have to pay $70", how));
    assert_says(owing(false), ("You owe Other $70", how));
    assert_says(
        panel(|game| offer(game, 0, 1)),
        (
            "Your turn",
            "Other is looking at your offer. It ends when you go on.",
        ),
    );
}

#[test]
fn the_panel_tells_what_the_others_are_doing() {
    assert_says(
        panel(their_turn),
        ("Other's turn", "About to roll the dice"),
    );
    assert_says(
        panel(|game| {
            their_turn(game);
            game.players[1].is_connected = false;
        }),
        ("Other's turn", "They lost the connection"),
    );
    assert_says(
        panel(|game| {
            their_turn(game);
            game.phase = Phase::AwaitingBuyDecision;
            game.players[1].position = 39;
        }),
        ("Other's turn", "Thinking about buying Boardwalk"),
    );
    assert_says(
        panel(|game| {
            their_turn(game);
            let (amount, creditor) = (70, None);
            game.phase = Phase::AwaitingPayment { amount, creditor };
        }),
        ("Other's turn", "Has to raise $70"),
    );
    assert_says(
        panel(|game| {
            let third = game.players[1].clone();
            game.players.push(third);
            game.players[2].id = uuid::Uuid::new_v4();
            game.players[2].name = "Third".to_owned();
            offer(game, 1, 2);
        }),
        ("Other's turn", "Waiting for Third to answer an offer"),
    );
    assert_says(
        panel(|game| offer(game, 1, 0)),
        (
            "Offer from Other",
            "The tiles in this offer are marked on the board",
        ),
    );
    assert_says(
        panel(|game| {
            their_turn(game);
            game.players[0].is_out = true;
        }),
        (
            "Other's turn",
            "You are bankrupt, but you can keep watching",
        ),
    );
}

#[test]
fn the_panel_follows_an_auction() {
    let title = "Auction: Boardwalk";
    assert_says(
        panel(|game| auction(game, 0, None, &[])),
        (title, "Anyone can bid. You have $1234."),
    );
    assert_says(
        panel(|game| auction(game, 50, Some(0), &[])),
        (title, "You have the highest bid"),
    );
    assert_says(
        panel(|game| auction(game, 50, Some(1), &[0])),
        (title, "Other has the highest bid. You passed."),
    );
    assert_says(
        panel(|game| auction(game, 1225, Some(1), &[])),
        (title, "Other has the highest bid. You only have $1234."),
    );
}

#[test]
fn the_panel_tells_who_won_and_whether_to_play_again() {
    let mut client = Client::in_game();
    let me = client.me;
    client.update(|game| game.phase = Phase::Over { winner: me });
    assert_says(said(&client), ("You win!", "Play again?"));
    for (ready, players, text) in [
        (0, 2, "Play again?"),
        (1, 2, "1 of 2 players want a rematch"),
        (0, 1, "The other players have left"),
    ] {
        client.receive(ServerMessage::RematchStatus { ready, players });
        assert_says(said(&client), ("You win!", text));
    }
    let other = client.other;
    client.update(|game| game.phase = Phase::Over { winner: other });
    assert_eq!(said(&client).0, "Other wins!");
}

#[test]
fn a_lost_connection_matters_more_than_anything_else() {
    let mut client = Client::in_game();
    client.network(NetworkEvent::Disconnected);
    let text = "The connection was lost. Trying to get back...";
    assert_eq!(said(&client).1, text);
}

#[test]
fn only_long_names_are_shortened() {
    assert_eq!(short_name("Ann"), "Ann");
    assert_eq!(short_name("Christopher"), "Christopher");
    // By how wide the letters are, not how many there are.
    assert_eq!(short_name("WWWWWWWWWWWW"), "WWWWWWW…");
    assert_eq!(short_name("ÉÉÉÉÉÉÉÉÉÉÉÉÉ ÉÉ"), "ÉÉÉÉÉÉÉÉÉÉÉ…");
}

#[test]
fn a_double_means_another_roll() {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    let state = client.snapshot();
    let roll = |player, dice| GameEvent::DiceRolled { player, dice };
    let turn = |player| GameEvent::TurnStarted { player };
    let mut receive = |events, current| {
        let mut state = state.clone();
        state.current_player = current;
        client.receive(ServerMessage::GameUpdated { events, state });
        said(&client)
    };
    assert_says(
        receive(vec![roll(me, (3, 3)), turn(me)], me),
        ("Your turn", "You rolled a double. Roll again!"),
    );
    assert_says(
        receive(vec![roll(me, (3, 4)), turn(other)], other),
        ("Other's turn", "About to roll the dice"),
    );
    assert_says(
        receive(vec![roll(other, (5, 5)), turn(other)], other),
        ("Other's turn", "Rolled a double, and goes again"),
    );
    // Three doubles lead to jail, and the next player.
    assert_says(
        receive(vec![roll(other, (5, 5)), turn(me)], me),
        ("Your turn", "Roll the dice"),
    );
}
