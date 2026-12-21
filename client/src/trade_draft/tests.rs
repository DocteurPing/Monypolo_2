use super::*;
use crate::test_client::Client;

/// "Me" owns 1 and 5, and "Other" owns 3 and 6.
fn game() -> (GameSnapshot, Uuid, Uuid) {
    let client = Client::new();
    let mut game = client.snapshot();
    for (tile, owner) in [
        (1, client.me),
        (5, client.me),
        (3, client.other),
        (6, client.other),
    ] {
        game.board[tile].set_owner(Some(owner));
    }
    (game, client.me, client.other)
}

#[test]
fn tiles_end_up_on_the_side_of_their_owner() {
    let (game, me, other) = game();
    let mut draft = TradeDraft::new(other);
    for tile in [1, 3, 5] {
        draft.toggle_tile(tile, &game, me).unwrap();
    }
    assert_eq!(draft.give.tiles, [1, 5]);
    assert_eq!(draft.take.tiles, [3]);
    draft.toggle_tile(1, &game, me).unwrap();
    assert_eq!(draft.give.tiles, [5]);
    assert!(draft.toggle_tile(39, &game, me).is_err(), "unowned");
    assert!(draft.toggle_tile(0, &game, me).is_err());
}

#[test]
fn tiles_of_someone_else_change_the_partner() {
    let (mut game, me, other) = game();
    let mut third = game.players[1].clone();
    third.id = Uuid::new_v4();
    game.board[8].set_owner(Some(third.id));
    let mut draft = TradeDraft::new(other);
    draft.toggle_tile(1, &game, me).unwrap();
    draft.toggle_tile(3, &game, me).unwrap();
    draft.toggle_tile(8, &game, me).unwrap();
    assert_eq!(draft.partner, third.id);
    assert_eq!(draft.take.tiles, [8]);
    assert_eq!(draft.give.tiles, [1], "that still counts");
}

#[test]
fn money_stays_between_nothing_and_everything() {
    let (game, me, other) = game();
    let mut draft = TradeDraft::new(other);
    draft.change_money(Side::Give, -10, &game, me);
    assert_eq!(draft.give.money, 0);
    for _ in 0..20 {
        draft.change_money(Side::Take, 100, &game, me);
    }
    assert_eq!(draft.take.money, 1234);
}

#[test]
fn money_only_goes_one_way() {
    let (game, me, other) = game();
    let mut draft = TradeDraft::new(other);
    draft.change_money(Side::Take, 100, &game, me);
    draft.change_money(Side::Give, 10, &game, me);
    assert_eq!((draft.give.money, draft.take.money), (0, 90));
    draft.change_money(Side::Give, 100, &game, me);
    assert_eq!((draft.give.money, draft.take.money), (10, 0));
    draft.change_money(Side::Give, -100, &game, me);
    assert_eq!((draft.give.money, draft.take.money), (0, 0));
}

#[test]
fn what_is_gone_cannot_be_traded_any_more() {
    let (mut game, me, other) = game();
    let mut draft = TradeDraft::new(other);
    for tile in [1, 5, 3] {
        draft.toggle_tile(tile, &game, me).unwrap();
    }
    draft.change_money(Side::Give, 500, &game, me);
    draft.take.jail_cards = 1;
    game.players[0].money = 100;
    game.board[5].set_owner(None);
    draft.update(&game, me);
    assert_eq!(draft.give.tiles, [1]);
    assert_eq!(draft.give.money, 100);
    assert_eq!(draft.take.tiles, [3]);
    assert_eq!(draft.take.jail_cards, 0);
}
