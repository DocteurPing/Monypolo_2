use super::*;
use crate::ui::board_tile::tile_color;
use shared::maps::map1::MAP1;
use shared::protocol::PLAYERS_PER_GAME;

/// The contrast ratio as defined by the WCAG.
fn contrast(a: Color, b: Color) -> f32 {
    let [a, b] = [a, b].map(|color| color.to_linear().luminance() + 0.05);
    a.max(b) / a.min(b)
}

#[test]
fn texts_on_tiles_and_players_are_readable() {
    let tiles = MAP1.iter().map(tile_color);
    let players = (0..*PLAYERS_PER_GAME.end()).map(player_color);
    for color in tiles.chain(players) {
        let contrast = contrast(color, ink_for(color));
        assert!(contrast >= 4.5, "{contrast} on {color:?}");
    }
}

#[test]
fn texts_on_panels_are_readable() {
    for background in [COLOR_PANEL, COLOR_BACKGROUND, COLOR_TABLE] {
        for text in [
            COLOR_TEXT_PRIMARY,
            COLOR_TEXT_SECONDARY,
            COLOR_ACCENT,
            COLOR_DANGER_TEXT,
            COLOR_SUCCESS,
            COLOR_WARNING,
        ] {
            let contrast = contrast(background, text);
            assert!(contrast >= 4.5, "{contrast} for {text:?} on {background:?}");
        }
    }
}

#[test]
fn every_player_has_their_own_color() {
    let colors: Vec<_> = (0..*PLAYERS_PER_GAME.end()).map(player_color).collect();
    for (seat, color) in colors.iter().enumerate() {
        assert!(!colors[..seat].contains(color));
    }
}

#[test]
fn texts_on_title_deeds_are_readable() {
    for text in [COLOR_DEED_INK, COLOR_DEED_INK_SECONDARY, COLOR_DEED_ACCENT] {
        let contrast = contrast(COLOR_DEED, text);
        assert!(contrast >= 4.5, "{contrast} for {text:?}");
    }
}
