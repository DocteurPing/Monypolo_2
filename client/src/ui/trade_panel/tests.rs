use super::*;
use crate::test_client::Client;
use bevy::input::keyboard::Key;
use shared::protocol::{ClientMessage, Phase, Rejection, ServerMessage, Trade};

fn items(money: u32, tiles: &[usize], jail_cards: u8) -> TradeItems {
    TradeItems {
        money,
        tiles: tiles.to_vec(),
        jail_cards,
    }
}

/// A game in which this player owns 1 and 5, and the other one 3 and a card to
/// leave jail.
fn trader() -> Client {
    let mut client = Client::in_game();
    let (me, other) = (client.me, client.other);
    client.update(|game| {
        game.board[1].set_owner(Some(me));
        game.board[5].set_owner(Some(me));
        game.board[3].set_owner(Some(other));
        game.players[1].jail_cards = 1;
    });
    client
}

fn offer(client: &mut Client, is_mine: bool) -> Trade {
    let (me, other) = (client.me, client.other);
    let (from, to) = if is_mine { (me, other) } else { (other, me) };
    let trade = Trade {
        id: 4,
        from,
        to,
        give: items(100, &[if is_mine { 1 } else { 3 }], 0),
        take: items(0, &[], 1),
    };
    client.update(|game| {
        game.current_player = from;
        game.trade = Some(trade.clone());
    });
    trade
}

#[test]
fn a_trade_is_put_together_on_the_board() {
    let mut client = trader();
    let to = client.other;
    client.click("Trade (T)");
    assert!(client.shows("Trade with Other"));
    assert!(client.shows("none of your tiles") && client.shows("no tiles of Other"));
    assert!(!client.has_button("Offer (Enter)"), "nothing to offer");
    assert!(!client.has_button("Roll (Space)"));
    assert!(!client.has_button("Other player"), "there is only one");
    assert!(!client.has_button("You give jail card"), "there is none");

    client.click_tile(1);
    client.click_tile(3);
    client.click("Give +100");
    client.click("Give -10");
    client.click("You get jail card");
    for text in ["Mediterranean", "Baltic Avenue", "$90"] {
        assert!(client.shows(text), "{text}");
    }
    assert!(client.state().is_highlighted(1) && client.state().is_highlighted(3));
    assert_eq!(client.sent(), []);

    client.click("Offer (Enter)");
    let (give, take) = (items(90, &[1], 0), items(0, &[3], 1));
    let message = ClientMessage::OfferTrade { to, give, take };
    assert_eq!(client.sent(), [message]);
}

#[test]
fn a_refused_offer_can_be_changed() {
    let mut client = trader();
    client.click("Trade (T)");
    client.click_tile(1);
    client.click("Take +10");
    client.click("Offer (Enter)");
    client.receive(ServerMessage::Rejected {
        reason: Rejection::InvalidTrade,
    });
    assert!(client.shows("This trade isn't possible"));
    assert!(client.shows("Trade with Other"));
    assert!(client.has_button("Offer (Enter)"));
}

#[test]
fn an_offer_waits_for_the_answer() {
    let mut client = trader();
    client.click("Trade (T)");
    client.click_tile(1);
    client.click("Give +100");
    client.click("You get jail card");
    offer(&mut client, true);
    assert!(!client.shows("Trade with Other"), "it was sent");
    assert!(client.shows("Other is looking at your offer. It ends when you go on."));
    assert!(client.has_button("Roll (Space)"));
    assert!(!client.has_button("Trade (T)"));
    client.click("Withdraw (T)");
    assert_eq!(client.sent(), [ClientMessage::WithdrawTrade]);
}

#[test]
fn an_offer_is_shown_from_the_own_point_of_view() {
    let mut client = trader();
    offer(&mut client, false);
    assert!(client.shows("Offer from Other"));
    let lines = |side| {
        let lines = lines_of(client.state(), side).into_iter();
        lines.map(|line| line.text).collect::<Vec<_>>()
    };
    assert_eq!(lines(Side::Give), ["a jail card"]);
    assert_eq!(lines(Side::Take), ["$100", "Baltic Avenue"]);
    assert!(client.state().is_highlighted(3));
    // Clicking only shows the tile.
    client.click_tile(1);
    assert!(client.state().trade_draft.is_none());
}

#[test]
fn an_offer_can_be_answered_with_buttons_or_keys() {
    let id = 4;
    for (button, key, accept) in [
        ("Accept (Y)", KeyCode::KeyY, true),
        ("Decline (N)", KeyCode::KeyN, false),
    ] {
        let answer = ClientMessage::AnswerTrade { id, accept };
        let mut client = trader();
        offer(&mut client, false);
        client.click(button);
        assert_eq!(client.sent(), std::slice::from_ref(&answer));
        client.update(|_| {});
        client.press(key, Key::Character("x".into()));
        assert_eq!(client.sent(), [answer]);
    }
}

#[test]
fn a_draft_ends_with_the_turn() {
    let mut client = trader();
    client.click("Trade (T)");
    let other = client.other;
    client.update(|game| game.current_player = other);
    assert!(!client.shows("Trade with Other"));
    assert!(!client.has_button("Trade (T)"));
    client.update(|game| {
        game.phase = Phase::AwaitingRoll;
        game.current_player = game.players[0].id;
    });
    assert!(client.has_button("Trade (T)"));
    client.click("Trade (T)");
    client.click("Cancel (T)");
    assert!(client.has_button("Roll (Space)"));
}

#[test]
fn tiles_that_cannot_be_traded_say_why() {
    let mut client = trader();
    client.click("Trade (T)");
    client.click_tile(39);
    assert!(client.shows("Nobody owns this tile"));
}

#[test]
fn the_partner_can_be_chosen() {
    let mut client = trader();
    client.update(|game| {
        for name in ["Out", "Third"] {
            let mut player = game.players[1].clone();
            player.id = uuid::Uuid::new_v4();
            player.name = name.to_owned();
            player.is_out = name == "Out";
            game.players.push(player);
        }
    });
    client.click("Trade (T)");
    assert!(client.shows("Trade with Other"));
    client.click("Other player");
    assert!(client.shows("Trade with Third"));
    client.click("Other player");
    assert!(client.shows("Trade with Other"));
}

#[test]
fn long_lists_are_cut_short() {
    let mut client = trader();
    let other = client.other;
    let tiles = [6, 8, 9, 11, 13, 14, 16];
    client.update(|game| {
        for tile in tiles {
            game.board[tile].set_owner(Some(other));
        }
    });
    client.click("Trade (T)");
    for tile in tiles {
        client.click_tile(tile);
    }
    assert!(client.shows("Connecticut"));
    assert!(!client.shows("St. Charles"));
    assert!(client.shows("and 4 more"));
}

#[test]
fn every_tile_fits_into_its_column() {
    let client = Client::new();
    for tile in &client.snapshot().board {
        let text = format!("{} (mortgaged)", short_name(tile));
        let width = crate::ui::fonts::em_width(&text) * LINE_FONT_SIZE;
        assert!(SWATCH_SIZE + LINE_GAP + width <= COLUMN_WIDTH, "{text}");
    }
}

#[test]
fn trades_are_only_offered_as_long_as_there_are_any_left() {
    let mut client = trader();
    client.update(|game| game.trades_left = 0);
    assert!(!client.has_button("Trade (T)"));
    assert!(client.has_button("Roll (Space)"));
}

#[test]
fn trades_are_only_offered_to_players_with_a_card_to_give() {
    let mut client = Client::in_game();
    let me = client.me;
    assert!(!client.has_button("Trade (T)"), "money alone");
    assert!(client.has_button("Roll (Space)"));
    client.update(|game| game.players[0].jail_cards = 1);
    assert!(client.has_button("Trade (T)"), "a jail card");
    client.update(|game| {
        game.players[0].jail_cards = 0;
        game.board[1].set_owner(Some(me));
        game.board[3].set_owner(Some(me));
    });
    assert!(client.has_button("Trade (T)"), "tiles");
    client.update(|game| game.board[3].set_houses(1));
    assert!(!client.has_button("Trade (T)"), "their group has a house");
    client.press(KeyCode::KeyT, Key::Character("t".into()));
    assert!(
        client.state().trade_draft.is_none(),
        "the key doesn't open it"
    );
}

#[test]
fn both_sides_have_to_give_something() {
    let mut client = trader();
    client.click("Trade (T)");
    assert!(client.shows("Click tiles on the board, or add money, on both sides"));
    client.click("Give +10");
    assert!(client.shows("Add what you want from Other in return"));
    assert!(!client.has_button("Offer (Enter)"), "it would be a gift");
    client.click("Give -10");
    client.click_tile(3);
    assert!(client.shows("Add what you give Other for it"));
    assert!(!client.has_button("Offer (Enter)"), "it would be begging");
    client.click_tile(5);
    assert!(client.shows("Click tiles to add or remove them"));
    assert!(client.has_button("Offer (Enter)"));
}
