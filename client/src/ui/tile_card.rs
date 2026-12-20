//! Details about a tile, in the bottom right corner: the one under the mouse,
//! or else the one the current player stands on.

use crate::game_state::GamesState;
use crate::screens::board::tile_at;
use crate::ui::board_tile::{tile_color, tile_name};
use crate::ui::theme;
use bevy::prelude::*;
use shared::board::Tile;
use shared::protocol::GameSnapshot;

const CARD_WIDTH: f32 = 250.0;
const ROWS: usize = 3;

#[derive(Component)]
pub(crate) struct CardTitle;

#[derive(Component)]
pub(crate) struct CardCell {
    row: usize,
    is_value: bool,
}

#[derive(Resource, Default)]
pub(crate) struct HoveredTile(pub(crate) Option<usize>);

pub(crate) fn spawn_tile_card(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(theme::SPACING_MD),
            right: Val::Px(theme::SPACING_MD),
            width: Val::Px(CARD_WIDTH),
            border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
            border_radius: theme::panel_radius(),
            flex_direction: FlexDirection::Column,
            overflow: Overflow::clip(),
            ..default()
        },
        theme::panel_style(),
        Name::new("TileCard"),
    ))
    .with_children(|card| {
        card.spawn((
            Node {
                padding: UiRect::all(Val::Px(theme::SPACING_SM)),
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(theme::COLOR_PANEL),
            CardTitle,
        ))
        .with_child((Text::default(), theme::body_font(15.0)));
        card.spawn(Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(Val::Px(theme::SPACING_MD), Val::Px(theme::SPACING_SM)),
            row_gap: Val::Px(theme::SPACING_XS),
            ..default()
        })
        .with_children(|rows| {
            for row in 0..ROWS {
                rows.spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    min_height: Val::Px(18.0),
                    ..default()
                })
                .with_children(|cells| {
                    for (is_value, color) in [
                        (false, theme::COLOR_TEXT_SECONDARY),
                        (true, theme::COLOR_TEXT_PRIMARY),
                    ] {
                        cells.spawn((
                            Text::default(),
                            theme::body_font(13.0),
                            TextColor(color),
                            CardCell { row, is_value },
                        ));
                    }
                });
            }
        });
    });
}

pub(crate) fn hover_system(
    windows: Query<&Window>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut hovered: ResMut<HoveredTile>,
) {
    let cursor = windows.iter().find_map(Window::cursor_position);
    hovered.0 = cameras.iter().find_map(|(camera, transform)| {
        let position = camera.viewport_to_world_2d(transform, cursor?).ok()?;
        tile_at(position)
    });
}

pub(crate) fn tile_card_system(
    state: Res<GamesState>,
    hovered: Res<HoveredTile>,
    mut titles: Query<(&Children, &mut BackgroundColor), With<CardTitle>>,
    mut cells: Query<(&CardCell, &mut Text), Without<CardTitle>>,
    mut title_texts: Query<(&mut Text, &mut TextColor), Without<CardCell>>,
) {
    let Some(game) = &state.game else {
        return;
    };
    let standing_on = game.player(game.current_player).map(|p| p.position);
    let Some(position) = hovered.0.or(standing_on) else {
        return;
    };
    let Some(tile) = game.board.get(position) else {
        return;
    };

    let color = tile_color(position, tile);
    for (children, mut background) in &mut titles {
        background.set_if_neq(BackgroundColor(color));
        for &child in children {
            if let Ok((mut text, mut ink)) = title_texts.get_mut(child) {
                text.set_if_neq(Text::new(tile_name(tile)));
                ink.set_if_neq(TextColor(theme::ink_for(color)));
            }
        }
    }
    let rows = describe_tile(tile, game);
    for (cell, mut text) in &mut cells {
        let content = rows.get(cell.row).map_or(
            "",
            |(label, value)| {
                if cell.is_value {
                    value
                } else {
                    label
                }
            },
        );
        text.set_if_neq(Text::new(content));
    }
}

/// Labels and values that explain what a tile does.
fn describe_tile(tile: &Tile, game: &GameSnapshot) -> Vec<(&'static str, String)> {
    let note = |text| vec![(text, String::new())];
    // How many tiles like this one the owner has.
    let owned_alike = |is_alike: fn(&Tile) -> bool| {
        let has_same_owner = |other: &&Tile| is_alike(other) && other.owner() == tile.owner();
        game.board.iter().filter(has_same_owner).count()
    };
    let rent = match tile {
        Tile::Go { amount } => return vec![("Collect", format!("${amount}"))],
        Tile::Tax { price } | Tile::LuxuryTax { price } => {
            return vec![("Pay", format!("${price}"))]
        }
        Tile::Chance(_) => return note("There are no cards yet"),
        Tile::Jail => return note("Just visiting"),
        Tile::GoToJail => return note("Go straight to jail"),
        Tile::FreeParking => return note("Nothing happens here"),
        Tile::Property { rents, level, .. } => {
            format!("${}", rents.get(level.clone() as usize).unwrap_or(&0))
        }
        Tile::Railroad { rents, owner, .. } => match (owner, &rents[..]) {
            (None, [one, .., all]) => format!("${one} to ${all}"),
            (_, rents) => {
                let owned = owned_alike(|tile| matches!(tile, Tile::Railroad { .. }));
                let rent = rents.get(owned.saturating_sub(1)).or(rents.last());
                format!("${}", rent.unwrap_or(&0))
            }
        },
        Tile::Utility { owner, .. } => {
            let owned = owned_alike(|tile| matches!(tile, Tile::Utility { .. }));
            let times = match owner {
                None => "4 or 10",
                Some(_) if owned > 1 => "10",
                Some(_) => "4",
            };
            format!("{times} x the dice")
        }
    };
    let owner = match tile.owner() {
        Some(owner) => game.player(owner).map_or("?", |owner| &owner.name),
        None => "nobody",
    };
    vec![
        ("Price", format!("${}", tile.price().unwrap_or_default())),
        ("Rent", rent),
        ("Owner", owner.to_owned()),
    ]
}

#[cfg(test)]
mod tests;
