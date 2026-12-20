use super::*;
use crate::maps::map1::MAP1;

const BROWN: [usize; 2] = [1, 3];

fn board(owner: Uuid, positions: &[usize]) -> Vec<Tile> {
    let mut board = MAP1.clone();
    for &position in positions {
        board[position].set_owner(Some(owner));
    }
    board
}

fn mortgage(board: &mut [Tile], position: usize) {
    board[position].deed_mut().unwrap().is_mortgaged = true;
}

#[test]
fn every_group_has_two_or_three_tiles() {
    let mut properties = 0;
    for tile in MAP1.iter() {
        if let Some(group) = tile.group() {
            properties += 1;
            assert!((2..=3).contains(&group_tiles(&MAP1, group).count()));
        }
    }
    assert_eq!(properties, 22);
}

#[test]
fn nobody_pays_rent_for_unowned_or_mortgaged_tiles() {
    let me = Uuid::new_v4();
    assert_eq!(rent(&MAP1, 39), None);
    assert_eq!(rent(&MAP1, 0), None);
    let mut board = board(me, &[39, 5]);
    assert_eq!(rent(&board, 39), Some(Rent::Fixed(50)));
    mortgage(&mut board, 39);
    assert_eq!(rent(&board, 39), None);
}

#[test]
fn a_full_set_doubles_the_rent_until_there_are_houses() {
    let me = Uuid::new_v4();
    assert_eq!(rent(&board(me, &[1]), 1), Some(Rent::Fixed(2)));
    let mut board = board(me, &BROWN);
    assert_eq!(rent(&board, 1), Some(Rent::Fixed(4)));
    // The rest of the set counts even while it is mortgaged.
    mortgage(&mut board, 3);
    assert_eq!(rent(&board, 1), Some(Rent::Fixed(4)));
    board[1].set_houses(1);
    assert_eq!(rent(&board, 1), Some(Rent::Fixed(10)));
    board[1].set_houses(HOTEL);
    assert_eq!(rent(&board, 1), Some(Rent::Fixed(250)));
}

#[test]
fn houses_need_an_unmortgaged_set_and_are_built_evenly() {
    let (me, other) = (Uuid::new_v4(), Uuid::new_v4());
    let half = board(me, &[1]);
    assert_eq!(build_cost(&half, 1, me), Err(Rejection::NeedsFullSet));
    let mut board = board(me, &[1, 3, 5]);
    assert_eq!(build_cost(&board, 1, me), Ok(50));
    assert_eq!(build_cost(&board, 1, other), Err(Rejection::NotYours));
    assert_eq!(build_cost(&board, 5, me), Err(Rejection::CannotBuildHere));
    assert_eq!(build_cost(&board, 99, me), Err(Rejection::NotYours));

    board[1].set_houses(1);
    assert_eq!(build_cost(&board, 1, me), Err(Rejection::BuildEvenly));
    assert_eq!(build_cost(&board, 3, me), Ok(50));
    for position in BROWN {
        board[position].set_houses(HOTEL);
        let result = build_cost(&board, position, me);
        assert!(result.is_err());
    }
    assert_eq!(build_cost(&board, 1, me), Err(Rejection::CannotBuildHere));

    for position in BROWN {
        board[position].set_houses(0);
    }
    mortgage(&mut board, 3);
    assert_eq!(build_cost(&board, 1, me), Err(Rejection::IsMortgaged));
}

#[test]
fn houses_are_sold_evenly_for_half_the_cost() {
    let me = Uuid::new_v4();
    let mut board = board(me, &[1, 3, 5]);
    assert_eq!(house_value(&board, 1, me), Err(Rejection::NoHouses));
    assert_eq!(house_value(&board, 5, me), Err(Rejection::NoHouses));
    board[1].set_houses(1);
    board[3].set_houses(2);
    assert_eq!(house_value(&board, 1, me), Err(Rejection::BuildEvenly));
    assert_eq!(house_value(&board, 3, me), Ok(25));
}

#[test]
fn sets_with_houses_can_be_neither_mortgaged_nor_traded() {
    let me = Uuid::new_v4();
    let mut board = board(me, &BROWN);
    assert_eq!(mortgage_value(&board, 1, me), Ok(30));
    assert_eq!(check_tradable(&board, 1, me), Ok(()));
    board[3].set_houses(1);
    assert_eq!(mortgage_value(&board, 1, me), Err(Rejection::HasHouses));
    assert_eq!(check_tradable(&board, 1, me), Err(Rejection::HasHouses));
}

#[test]
fn lifting_a_mortgage_costs_interest() {
    let me = Uuid::new_v4();
    let mut board = board(me, &[5, 12]);
    assert_eq!(lift_cost(&board, 5, me), Err(Rejection::NotMortgaged));
    for position in [5, 12] {
        mortgage(&mut board, position);
    }
    assert_eq!(mortgage_value(&board, 5, me), Err(Rejection::IsMortgaged));
    assert_eq!(lift_cost(&board, 5, me), Ok(110));
    assert_eq!(lift_cost(&board, 12, me), Ok(83), "7.50 is rounded up");
}

#[test]
fn everything_that_can_be_sold_counts_as_raisable() {
    let me = Uuid::new_v4();
    let mut board = board(me, &[1, 3, 5, 12]);
    mortgage(&mut board, 12);
    board[1].set_houses(2);
    board[3].set_houses(1);
    assert_eq!(raisable(&board, me), 3 * 25 + 30 + 30 + 100);
    assert_eq!(raisable(&board, Uuid::new_v4()), 0);
}
