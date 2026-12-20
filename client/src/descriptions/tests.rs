use super::*;
use crate::test_client::Client;

#[test]
fn trades_are_described_from_both_sides() {
    let client = Client::new();
    let game = client.snapshot();
    let trade = |give, take| Trade {
        id: 1,
        from: client.me,
        to: client.other,
        give,
        take,
    };
    let items = |money, tiles: &[usize], jail_cards| TradeItems {
        money,
        tiles: tiles.to_vec(),
        jail_cards,
    };
    let offered = |give, take| {
        let trade = trade(give, take);
        describe_event(&GameEvent::TradeOffered { trade }, &game)
            .unwrap()
            .0
    };
    assert_eq!(
        offered(items(100, &[], 0), items(0, &[39], 0)),
        "Me offers Other $100 for Boardwalk"
    );
    assert_eq!(
        offered(items(5, &[1, 3], 2), items(0, &[], 0)),
        "Me offers Other $5, Mediterranean Avenue, Baltic Avenue and 2 jail cards for nothing"
    );
}
