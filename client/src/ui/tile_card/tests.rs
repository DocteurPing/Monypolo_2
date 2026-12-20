use super::*;
use crate::test_client::Client;
use uuid::Uuid;

/// What the card says about a tile, after some tiles were bought by "Me".
fn describe(position: usize, mine: &[usize], change: fn(&mut [Tile])) -> Vec<(String, String)> {
    let client = Client::new();
    let mut game = client.snapshot();
    for &tile in mine {
        game.board[tile].set_owner(Some(client.me));
    }
    change(&mut game.board);
    describe_tile(position, &game)
}

fn rent(position: usize, mine: &[usize]) -> (String, String) {
    let rows = describe(position, mine, |_| {});
    let rent = rows
        .into_iter()
        .find(|(label, _)| label.starts_with("Rent"));
    rent.unwrap()
}

fn row(label: &str, value: &str) -> (String, String) {
    (label.to_owned(), value.to_owned())
}

#[test]
fn a_property_is_fully_explained() {
    let rows = describe(39, &[39], |_| {});
    assert_eq!(
        rows,
        [
            row("Owner", "Me"),
            row("Price", "$400"),
            row("Rent", "$50"),
            row("1 or 2 houses", "$200 or $600"),
            row("3 or 4 houses", "$1400 or $1700"),
            row("Hotel", "$2000"),
            row("Cost of a house", "$200"),
        ]
    );
    assert_eq!(describe(39, &[], |_| {})[0], row("Owner", "nobody"));
}

#[test]
fn the_rent_is_what_has_to_be_paid_now() {
    assert_eq!(rent(39, &[37, 39]), row("Rent, full set", "$100"));
    let with_houses = |change| describe(39, &[37, 39], change)[2].clone();
    assert_eq!(
        with_houses(|board| board[39].set_houses(1)),
        row("Rent, 1 house", "$200")
    );
    assert_eq!(
        with_houses(|board| board[39].set_houses(3)),
        row("Rent, 3 houses", "$1400")
    );
    assert_eq!(
        with_houses(|board| board[39].set_houses(HOTEL)),
        row("Rent, hotel", "$2000")
    );
    assert_eq!(
        with_houses(|board| board[39].deed_mut().unwrap().is_mortgaged = true),
        row("Rent, mortgaged", "$0")
    );
}

#[test]
fn the_rent_of_railroads_depends_on_how_many_the_owner_has() {
    assert_eq!(rent(5, &[]), row("Rent", "$25 to $200"));
    assert_eq!(rent(5, &[5]), row("Rent", "$25"));
    assert_eq!(rent(5, &[5, 15]), row("Rent", "$50"));
    assert_eq!(rent(5, &[5, 15, 25, 35]), row("Rent", "$200"));
    let others = rent(5, &[15]);
    assert_eq!(others, row("Rent", "$25 to $200"), "someone else's");
}

#[test]
fn the_rent_of_utilities_depends_on_the_dice() {
    assert_eq!(rent(12, &[]), row("Rent", "4 or 10 x the dice"));
    assert_eq!(rent(12, &[12]), row("Rent", "4 x the dice"));
    assert_eq!(rent(12, &[12, 28]), row("Rent", "10 x the dice"));
}

#[test]
fn every_tile_is_explained() {
    let game = Client::new().snapshot();
    for position in 0..game.board.len() {
        let rows = describe_tile(position, &game);
        assert!((1..=ROWS).contains(&rows.len()), "tile {position}");
    }
}

#[test]
fn the_card_shows_the_tile_under_the_mouse_or_the_one_that_was_clicked() {
    let mut client = Client::in_game();
    client.update(|game| game.players[0].position = 39);
    assert!(client.shows("Boardwalk"), "where the current player is");
    client.click_tile(1);
    // The mouse has left the board again.
    assert!(client.shows("Mediterranean Avenue"));
    client.click_tile(1);
    assert!(client.shows("Boardwalk"));
}

/// A game in which this player owns both brown tiles and the first railroad.
fn owner() -> Client {
    let mut client = Client::in_game();
    let me = client.me;
    client.update(|game| {
        for tile in [1, 3, 5] {
            game.board[tile].set_owner(Some(me));
        }
    });
    client
}

#[test]
fn a_clicked_tile_can_be_built_on_and_mortgaged() {
    use shared::protocol::ClientMessage;
    let position = 1;
    let mut client = owner();
    assert!(!client.has_button("Build"));
    client.click_tile(position);
    assert!(client.shows("Build -$50"));
    assert!(client.shows("Mortgage +$30"));
    client.click("Build");
    assert_eq!(client.sent(), [ClientMessage::Build { position }]);

    client.update(|game| game.board[position].set_houses(1));
    assert!(!client.has_button("Build"), "the other one is next");
    assert!(!client.has_button("Mortgage"), "there is a house");
    assert!(client.shows("Sell +$25"));
    client.click("Sell");
    assert_eq!(client.sent(), [ClientMessage::SellHouse { position }]);
}

#[test]
fn a_mortgage_can_be_paid_back() {
    use shared::protocol::ClientMessage;
    let position = 5;
    let mut client = owner();
    client.click_tile(position);
    client.click("Mortgage");
    assert_eq!(client.sent(), [ClientMessage::Mortgage { position }]);
    client.update(|game| game.board[position].deed_mut().unwrap().is_mortgaged = true);
    assert!(client.shows("Pay back -$110"));
    client.click("Pay back");
    assert_eq!(client.sent(), [ClientMessage::LiftMortgage { position }]);
}

#[test]
fn tiles_are_only_managed_when_it_is_possible() {
    let deals = ["Build", "Sell", "Mortgage", "Pay back"];
    let mut client = owner();
    client.click_tile(37);
    assert!(deals.iter().all(|deal| !client.has_button(deal)));
    client.click_tile(1);
    client.update(|game| game.players[0].money = 49);
    assert!(!client.has_button("Build"), "too expensive");
    assert!(client.has_button("Mortgage"));
    let other = client.other;
    client.update(|game| game.current_player = other);
    assert!(deals.iter().all(|deal| !client.has_button(deal)));
}

#[test]
fn a_clicked_tile_makes_room_for_one_that_is_offered() {
    use shared::protocol::Phase;
    let mut client = owner();
    client.click_tile(1);
    client.update(|game| {
        game.players[0].position = 39;
        game.phase = Phase::AwaitingBuyDecision;
    });
    assert!(client.shows("Boardwalk"));
    assert_eq!(client.state().selected_tile, None);
    // Raising money for it doesn't let go of the tile again.
    client.click_tile(5);
    client.update(|game| game.players[0].money += 1);
    assert_eq!(client.state().selected_tile, Some(5));
}

#[test]
fn own_tiles_invite_to_be_clicked() {
    let hint = "Click the tile to manage it";
    let mut client = owner();
    client.update(|game| game.players[0].position = 1);
    assert!(client.shows(hint));
    client.click_tile(1);
    assert!(!client.shows(hint));
    client.update(|game| game.board[1].set_owner(Some(Uuid::new_v4())));
    assert!(!client.shows(hint));
}
