//! Details about a tile, in the bottom right corner, and what its owner can do
//! with it. See [`GamesState::shown_tile`] for which one it is.

use crate::game_state::{player_name, Center, GamesState};
use crate::screens::board::tile_at;
use crate::ui::actions::{self, TileDeal};
use crate::ui::board_tile::{tile_color, tile_name};
use crate::ui::buttons::{spawn_live_button, ActionButton, ButtonKind};
use crate::ui::live::{LiveBackground, LiveText, LiveTextColor, ShownWhen};
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use crate::ui::{fonts, theme};
use bevy::prelude::*;
use bevy::text::LetterSpacing;
use shared::board::{Tile, HOTEL};
use shared::estate::{self, Rent};
use shared::protocol::GameSnapshot;

const CARD_WIDTH: f32 = 270.0;
const PADDING: f32 = 14.0;
const ROWS: usize = 7;
const ROW_HEIGHT: f32 = 15.0;
const BUTTON_HEIGHT: f32 = 30.0;
const TOAST_SECONDS: f32 = 3.0;

fn shown_tile(state: &GamesState) -> Option<(&Tile, &GameSnapshot)> {
    let game = state.game.as_ref()?;
    Some((game.board.get(state.shown_tile()?)?, game))
}

pub(crate) fn spawn_tile_card(hud: &mut ChildSpawnerCommands) {
    let color = |state: &GamesState| {
        shown_tile(state).map_or(theme::COLOR_PANEL, |(tile, _)| tile_color(tile))
    };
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
        // A title deed of the board game: dark ink on cream paper.
        BackgroundColor(theme::COLOR_DEED),
        BorderColor::all(theme::COLOR_DEED_EDGE),
        theme::deco_outline(),
        Name::new("TileCard"),
    ))
    .with_children(|card| {
        let ink = move |state: &GamesState| theme::ink_for(color(state));
        card.spawn((
            Node {
                padding: UiRect::all(Val::Px(4.0)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            LiveBackground::new(color),
        ))
        .with_children(|band| {
            band.spawn((
                Text::new("TITLE DEED"),
                theme::body_font(9.0),
                LetterSpacing::Rem(0.2),
                LiveTextColor::new(ink),
                ShownWhen::new(|state| {
                    shown_tile(state).is_some_and(|(tile, _)| tile.deed().is_some())
                }),
            ));
            band.spawn((
                LiveText::new(|state| {
                    shown_tile(state)
                        .map_or_else(String::new, |(tile, _)| tile_name(tile).to_owned())
                }),
                LiveTextColor::new(ink),
                theme::strong_font(15.0),
            ));
        });
        card.spawn(Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(Val::Px(PADDING), Val::Px(6.0)),
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|content| {
            for row in 0..ROWS {
                spawn_row(content, row);
            }
            spawn_deals(content);
        });
    });
}

fn spawn_row(content: &mut ChildSpawnerCommands, row: usize) {
    let cells = move |state: &GamesState| {
        let game = state.game.as_ref()?;
        describe_tile(state.shown_tile()?, game)
            .into_iter()
            .nth(row)
    };
    content
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                min_height: Val::Px(ROW_HEIGHT),
                ..default()
            },
            ShownWhen::new(move |state| cells(state).is_some()),
        ))
        .with_children(|content| {
            content.spawn((
                LiveText::new(move |state| cells(state).map_or_else(String::new, |(l, _)| l)),
                theme::body_font(12.0),
                TextColor(theme::COLOR_DEED_INK_SECONDARY),
            ));
            content.spawn((
                LiveText::new(move |state| cells(state).map_or_else(String::new, |(_, v)| v)),
                theme::body_font(12.0),
                TextColor(theme::COLOR_DEED_INK),
            ));
        });
}

/// What can be done with the tile that was clicked, or how to get there.
fn spawn_deals(content: &mut ChildSpawnerCommands) {
    type Deal = (
        &'static str,
        ButtonKind,
        &'static str,
        fn(&GamesState) -> Option<TileDeal>,
    );
    let deals: [Deal; 4] = [
        ("Build", ButtonKind::Primary, "-", actions::build),
        ("Sell", ButtonKind::Secondary, "+", actions::sell_house),
        ("Mortgage", ButtonKind::Secondary, "+", actions::mortgage),
        ("Pay back", ButtonKind::Primary, "-", actions::lift_mortgage),
    ];
    content
        .spawn(Node {
            column_gap: Val::Px(theme::SPACING_SM),
            margin: UiRect::vertical(Val::Px(theme::SPACING_XS)),
            ..default()
        })
        .with_children(|row| {
            let inner_width = CARD_WIDTH - 2.0 * (PADDING + theme::PANEL_BORDER_WIDTH);
            let size = Vec2::new((inner_width - theme::SPACING_SM) / 2.0, BUTTON_HEIGHT);
            for (name, kind, sign, deal) in deals {
                let label = LiveText::new(move |state| {
                    let amount = deal(state).map_or(0, |(_, amount)| amount);
                    format!("{name} {sign}${amount}")
                });
                let action = ActionButton::new(move |state| deal(state).map(|(action, _)| action));
                spawn_live_button(row, name, label, kind, size, action);
            }
            row.spawn((
                Text::new("Click the tile to manage it"),
                theme::body_font(12.0),
                TextColor(theme::COLOR_DEED_ACCENT),
                ShownWhen::new(can_be_selected),
            ));
        });
}

/// Whether clicking the tile that is shown would offer something to do with it.
fn can_be_selected(state: &GamesState) -> bool {
    let Some((tile, game)) = shown_tile(state) else {
        return false;
    };
    let is_selected = state.selected_tile == state.shown_tile();
    !is_selected
        && state.center() == Center::Turn
        && game.current_player == state.id
        && tile.owner() == Some(state.id)
}

pub(crate) fn hover_system(
    windows: Query<&Window>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut state: ResMut<GamesState>,
) {
    let cursor = windows.iter().find_map(Window::cursor_position);
    state.hovered_tile = cameras.iter().find_map(|(camera, transform)| {
        let position = camera.viewport_to_world_2d(transform, cursor?).ok()?;
        tile_at(position)
    });
}

/// Selects the tile that is clicked, or adds it to the trade that the player is
/// putting together.
pub(crate) fn tile_click_system(
    mouse: Res<ButtonInput<MouseButton>>,
    buttons: Query<&Interaction, With<Button>>,
    mut state: ResMut<GamesState>,
    mut commands: Commands,
    mut toast_count: ResMut<ToastCount>,
) {
    let is_on_button = buttons.iter().any(|button| *button != Interaction::None);
    if !mouse.just_pressed(MouseButton::Left) || is_on_button {
        return;
    }
    let Some(position) = state.hovered_tile else {
        return;
    };
    let state = &mut *state;
    if state.center() != Center::TradeDraft {
        let is_selected = state.selected_tile == Some(position);
        state.selected_tile = (!is_selected).then_some(position);
        return;
    }
    if let (Some(draft), Some(game)) = (&mut state.trade_draft, &state.game) {
        if let Err(reason) = draft.toggle_tile(position, game, state.id) {
            let (text, kind) = (reason.to_owned(), ToastKind::Warning);
            spawn_toast(&mut commands, text, kind, TOAST_SECONDS, &mut toast_count);
        }
    }
}

/// Labels and values that explain what a tile does.
fn describe_tile(position: usize, game: &GameSnapshot) -> Vec<(String, String)> {
    let Some(tile) = game.board.get(position) else {
        return vec![];
    };
    let row = |label: &str, value: String| (label.to_owned(), value);
    let note = |text: &str| vec![row(text, String::new())];
    match tile {
        Tile::Go { amount } => return vec![row("Collect", format!("${amount}"))],
        Tile::Tax { price } | Tile::LuxuryTax { price } => {
            return vec![row("Pay", format!("${price}"))]
        }
        Tile::Chance | Tile::CommunityChest => return note("Draw a card"),
        Tile::Jail => return note("Just visiting"),
        Tile::GoToJail => return note("Go straight to jail"),
        Tile::FreeParking => return note("Nothing happens here"),
        Tile::Property { .. } | Tile::Railroad { .. } | Tile::Utility { .. } => {}
    }
    let owner = tile.owner().map(|owner| player_name(game, owner));
    let mut rows = vec![
        // Next to "Owner" on the card.
        row("Owner", fonts::fit_width(owner.unwrap_or("nobody"), 13.0)),
        row("Price", format!("${}", tile.price().unwrap_or_default())),
        current_rent(position, tile, &game.board),
    ];
    if let Tile::Property {
        rents, house_cost, ..
    } = tile
    {
        rows.extend([
            row("1 or 2 houses", format!("${} or ${}", rents[1], rents[2])),
            row("3 or 4 houses", format!("${} or ${}", rents[3], rents[4])),
            row("Hotel", format!("${}", rents[5])),
            row("Cost of a house", format!("${house_cost}")),
        ]);
    }
    rows
}

/// What has to be paid here now, or would have to be.
fn current_rent(position: usize, tile: &Tile, board: &[Tile]) -> (String, String) {
    let label = match tile.houses() {
        _ if tile.is_mortgaged() => "Rent, mortgaged".to_owned(),
        HOTEL => "Rent, hotel".to_owned(),
        1 => "Rent, 1 house".to_owned(),
        houses @ 2.. => format!("Rent, {houses} houses"),
        0 => {
            let has_set = tile.group().zip(tile.owner());
            let is_doubled =
                has_set.is_some_and(|(group, owner)| estate::owns_group(board, group, owner));
            if is_doubled { "Rent, full set" } else { "Rent" }.to_owned()
        }
    };
    let value = match (estate::rent(board, position), tile) {
        (Some(Rent::Fixed(amount)), _) => format!("${amount}"),
        (Some(Rent::TimesDice(times)), _) => format!("{times} x the dice"),
        (None, _) if tile.is_mortgaged() => "$0".to_owned(),
        (None, Tile::Property { rents, .. }) => format!("${}", rents[0]),
        (None, Tile::Railroad { rents, .. }) => format!("${} to ${}", rents[0], rents[3]),
        (None, _) => "4 or 10 x the dice".to_owned(),
    };
    (label, value)
}

#[cfg(test)]
mod tests;
