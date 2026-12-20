use super::*;
use crate::test_client::Client;

/// What the card says about a tile, after some tiles were bought by "Me".
fn describe(position: usize, mine: &[usize]) -> Vec<(&'static str, String)> {
    let client = Client::new();
    let mut game = client.snapshot();
    for &tile in mine {
        game.board[tile].set_owner(Some(client.me));
    }
    describe_tile(&game.board[position], &game)
}

fn rent(position: usize, mine: &[usize]) -> String {
    let rows = describe(position, mine);
    let rent = rows.into_iter().find(|(label, _)| *label == "Rent");
    rent.unwrap().1
}

#[test]
fn a_property_has_a_price_a_rent_and_an_owner() {
    let rows = |owner: &str| {
        vec![
            ("Price", "$400".to_owned()),
            ("Rent", "$50".to_owned()),
            ("Owner", owner.to_owned()),
        ]
    };
    assert_eq!(describe(39, &[]), rows("nobody"));
    assert_eq!(describe(39, &[39]), rows("Me"));
}

#[test]
fn the_rent_of_railroads_depends_on_how_many_the_owner_has() {
    assert_eq!(rent(5, &[]), "$25 to $200");
    assert_eq!(rent(5, &[5]), "$25");
    assert_eq!(rent(5, &[5, 15]), "$50");
    assert_eq!(rent(5, &[5, 15, 25, 35]), "$200");
    assert_eq!(rent(5, &[15]), "$25 to $200", "someone else's");
}

#[test]
fn the_rent_of_utilities_depends_on_the_dice() {
    assert_eq!(rent(12, &[]), "4 or 10 x the dice");
    assert_eq!(rent(12, &[12]), "4 x the dice");
    assert_eq!(rent(12, &[12, 28]), "10 x the dice");
}

#[test]
fn every_tile_is_explained() {
    let game = Client::new().snapshot();
    for tile in &game.board {
        let rows = describe_tile(tile, &game);
        assert!((1..=ROWS).contains(&rows.len()), "{tile:?}");
    }
}

#[test]
fn the_card_shows_the_tile_under_the_mouse() {
    let mut client = Client::in_game();
    client.update(|game| game.players[0].position = 39);
    assert!(client.shows("Boardwalk"), "where the current player is");
    let card = |client: &mut Client, position| {
        let world = client.app.world_mut();
        world.resource_mut::<HoveredTile>().0 = position;
        // Without a window there is no mouse, so `hover_system` can't run.
        world.run_system_cached(tile_card_system).unwrap();
    };
    card(&mut client, Some(1));
    assert!(client.shows("Mediterranean Avenue"));
    card(&mut client, None);
    assert!(client.shows("Boardwalk"));
}
