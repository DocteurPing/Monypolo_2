use super::*;
use crate::test_client::Client;

const TILES: usize = 40;

fn center(tile: usize) -> Vec2 {
    let (col, row) = generate_positions()[tile];
    tile_center(col, row)
}

#[test]
fn a_tile_is_found_by_any_point_on_it() {
    assert_eq!(generate_positions().len(), TILES);
    for tile in 0..TILES {
        for offset in [
            Vec2::ZERO,
            Vec2::X * TILE_WIDTH * 0.45,
            Vec2::NEG_Y * TILE_HEIGHT * 0.45,
        ] {
            assert_eq!(tile_at(center(tile) + offset), Some(tile));
        }
    }
}

#[test]
fn there_is_no_tile_in_the_middle_or_outside() {
    assert_eq!(tile_at(BOARD_CENTER), None);
    assert_eq!(tile_at(center(0) + Vec2::Y * TILE_HEIGHT), None);
    assert_eq!(tile_at(center(10) + Vec2::X * TILE_WIDTH), None);
}

#[test]
fn the_whole_board_is_in_view() {
    for tile in 0..TILES {
        let distance =
            (center(tile) - VIEW_CENTER).abs() + Vec2::new(TILE_WIDTH, TILE_HEIGHT) / 2.0;
        assert!(distance.cmple(VIEW_SIZE / 2.0).all(), "tile {tile}");
    }
}

#[test]
fn tokens_walk_over_every_tile_in_between() {
    let spot = center(2).extend(40.0);
    let walk = TokenMove::between(38, 2, spot);
    let tiles: Vec<_> = walk.path.iter().map(|p| tile_at(p.truncate())).collect();
    assert_eq!(tiles, [Some(39), Some(0), Some(1), Some(2)]);
    assert_eq!(walk.path.last(), Some(&spot));
}

#[test]
fn tokens_jump_when_the_dice_cannot_have_taken_them_there() {
    let spot = center(10).extend(40.0);
    let jump = TokenMove::between(30, 10, spot);
    assert_eq!(jump.path, [spot]);
}

#[test]
fn a_token_waits_for_the_dice_and_then_arrives_in_time() {
    let spot = center(3).extend(40.0);
    let start = center(0).extend(40.0);
    let mut token_move = TokenMove::between(0, 3, spot);
    let duration = token_move.duration();
    assert_eq!(token_move.position(start), Some(start));
    token_move.elapsed += duration - 0.01;
    assert!(token_move.position(start).is_some());
    token_move.elapsed += 0.02;
    assert_eq!(token_move.position(start), None);
}

#[test]
fn tokens_on_the_same_tile_do_not_hide_each_others_initials() {
    // From the middle of a token's head to the corners of the letter on it.
    let letter = [(-4.0, -5.0), (4.0, -5.0), (-4.0, 5.0), (4.0, 5.0)].map(Vec2::from);
    let client = Client::new();
    let mut player = client.snapshot().players[0].clone();
    player.position = 5;
    for count in 1..=6 {
        let spots = token_spots(&vec![player.clone(); count]);
        for spot in &spots {
            let distance = |tile: &usize| center(*tile).distance(spot.truncate());
            let closest = (0..TILES).min_by(|a, b| distance(a).total_cmp(&distance(b)));
            assert_eq!(closest, Some(5), "{spot} with {count} players");
            for in_front in spots.iter().filter(|other| other.z > spot.z) {
                for corner in letter {
                    let corner = spot.truncate() + corner;
                    let is_visible = corner.distance(in_front.truncate()) > TOKEN_RADIUS + 2.0;
                    assert!(is_visible, "{spot} with {count} players");
                }
            }
        }
    }
}
