//! Draws every screen and looks at the pictures. They are saved in
//! `target/pictures`, to look at them yourself:
//!
//! ```bash
//! cargo test -p client pictures -- --ignored
//! ```

use crate::test_client::Client;
use crate::window_tests::{items, Item, Scene, SCENES};
use bevy::math::{Rect, Vec2};
use std::collections::HashMap;
use std::path::Path;

/// How different two colors have to be, out of 255, to tell them apart.
const CONTRAST: u8 = 60;
/// The part of a tile that has its name on it, in pixels.
const TILE_CENTER: Vec2 = Vec2::new(40.0, 20.0);

fn difference(a: [u8; 3], b: [u8; 3]) -> u8 {
    let differences = a.iter().zip(b).map(|(a, b)| a.abs_diff(b));
    differences.max().unwrap_or(0)
}

/// Draws one screen and lists what can't be seen on it.
fn problems_of((name, go_there): Scene, folder: &Path) -> Vec<String> {
    let mut client = Client::with_pictures();
    client.sign_in();
    go_there(&mut client);
    client.wait(1.0);
    let picture = client.take_picture();
    let picture = picture.try_into_dynamic().unwrap().to_rgb8();
    picture.save(folder.join(format!("{name}.png"))).unwrap();

    let colors = |area: Rect| {
        let area = area.as_urect();
        let points = (area.min.x..area.max.x)
            .flat_map(move |x| (area.min.y..area.max.y).map(move |y| (x, y)));
        points.map(|(x, y)| picture.get_pixel(x, y).0)
    };
    let mut problems = vec![];
    for Item { label, area, .. } in items(&mut client) {
        let mut counts = HashMap::new();
        for color in colors(area) {
            *counts.entry(color).or_insert(0) += 1;
        }
        // Mostly what it is written on.
        let most_common = counts.iter().max_by_key(|(_, count)| **count);
        let is_visible = most_common.is_some_and(|(&behind, _)| {
            let mut colors = counts.keys();
            colors.any(|&color| difference(color, behind) >= CONTRAST)
        });
        if !is_visible {
            problems.push(format!("{name}: {label:?} can't be seen"));
        }
    }
    let tiles = client.state().game.as_ref().map_or(0, |g| g.board.len());
    // In the corner, nothing is in front of the background.
    let background = picture.get_pixel(1, 1).0;
    for tile in 0..tiles {
        let area = Rect::from_center_size(client.tile_on_screen(tile), TILE_CENTER);
        if !colors(area).any(|color| difference(color, background) >= CONTRAST) {
            problems.push(format!("{name}: tile {tile} can't be seen"));
        }
    }
    problems
}

#[test]
#[ignore = "needs a graphics driver"]
fn pictures_show_everything() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/pictures");
    std::fs::create_dir_all(&folder).unwrap();
    // `PICTURES=end,trade` only draws the scenes with these words in their name.
    let wanted = std::env::var("PICTURES").unwrap_or_default();
    let is_wanted =
        |(name, _): &Scene| wanted.is_empty() || wanted.split(',').any(|word| name.contains(word));
    let problems: Vec<_> = SCENES
        .into_iter()
        .filter(is_wanted)
        .flat_map(|scene| problems_of(scene, &folder))
        .collect();
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
