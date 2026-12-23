//! A private game that has not started yet: its code, and who is there.

use crate::game_state::GamesState;
use crate::ui::actions::{self, is_host};
use crate::ui::board_tile::initial;
use crate::ui::buttons::{spawn_button, spawn_live_button, ActionButton, ButtonKind};
use crate::ui::live::{LiveText, ShownWhen};
use crate::ui::scoreboard::spawn_badge;
use crate::ui::{fonts, theme};
use bevy::prelude::*;
use shared::protocol::{RoomPlayer, PLAYERS_PER_GAME};

/// Wide enough for the longest line above the players.
const CONTENT_WIDTH: f32 = 350.0;
const ROW_HEIGHT: f32 = 26.0;
const BUTTON_SIZE: Vec2 = Vec2::new(CONTENT_WIDTH, 52.0);
const ADD_BUTTON_SIZE: Vec2 = Vec2::new(130.0, 30.0);
const REMOVE_BUTTON_SIZE: Vec2 = Vec2::new(70.0, 22.0);

/// Is hidden while the player isn't in a private game.
pub(crate) fn spawn_room_panel(screen: &mut ChildSpawnerCommands) {
    screen
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(theme::SPACING_SM),
                padding: UiRect::all(Val::Px(theme::SPACING_XL)),
                border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                border_radius: theme::panel_radius(),
                ..default()
            },
            theme::panel_style(),
            ShownWhen::new(|state| state.room.is_some()),
            Name::new("RoomPanel"),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("Your friends can join with this code"),
                theme::body_font(16.0),
                TextColor(theme::COLOR_TEXT_SECONDARY),
            ));
            panel.spawn((
                LiveText::new(|state| {
                    let room = state.room.as_ref();
                    room.map_or_else(String::new, |room| room.code.clone())
                }),
                theme::heading_font(56.0),
                TextColor(theme::COLOR_ACCENT),
            ));
            panel
                .spawn(Node {
                    width: Val::Px(CONTENT_WIDTH),
                    height: Val::Px(ADD_BUTTON_SIZE.y),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                })
                .with_children(|header| {
                    header.spawn((
                        LiveText::new(|state| {
                            let count = state.room.as_ref().map_or(0, |room| room.players.len());
                            format!("Players ({count} of {})", PLAYERS_PER_GAME.end())
                        }),
                        theme::body_font(16.0),
                        TextColor(theme::COLOR_TEXT_SECONDARY),
                    ));
                    let add = ActionButton::new(actions::add_computer);
                    let kind = ButtonKind::Secondary;
                    spawn_button(header, "Add a computer", kind, ADD_BUTTON_SIZE, add);
                });
            // Has room for everyone, so that nothing moves when someone comes
            // or leaves.
            panel
                .spawn(Node {
                    width: Val::Px(CONTENT_WIDTH),
                    height: Val::Px(ROW_HEIGHT * *PLAYERS_PER_GAME.end() as f32),
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|list| {
                    for seat in 0..*PLAYERS_PER_GAME.end() {
                        spawn_player(list, seat);
                    }
                });
            // Either the button, or why it isn't there.
            panel
                .spawn(Node {
                    width: Val::Px(BUTTON_SIZE.x),
                    height: Val::Px(BUTTON_SIZE.y),
                    margin: UiRect::top(Val::Px(theme::SPACING_SM)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_children(|slot| {
                    let start = ActionButton::new(actions::start_room);
                    let kind = ButtonKind::Primary;
                    spawn_button(slot, "Start game", kind, BUTTON_SIZE, start);
                    slot.spawn((
                        LiveText::new(|state| status(state).unwrap_or_default()),
                        theme::body_font(16.0),
                        TextColor(theme::COLOR_TEXT_PRIMARY),
                        TextLayout::justify(Justify::Center),
                        ShownWhen::new(|state| actions::start_room(state).is_none()),
                    ));
                });
        });
}

fn player(state: &GamesState, seat: usize) -> Option<&RoomPlayer> {
    state.room.as_ref()?.players.get(seat)
}

/// The color is the one that the player gets if the game starts now.
fn spawn_player(list: &mut ChildSpawnerCommands, seat: usize) {
    list.spawn((
        Node {
            height: Val::Px(ROW_HEIGHT),
            align_items: AlignItems::Center,
            column_gap: Val::Px(theme::SPACING_SM),
            ..default()
        },
        ShownWhen::new(move |state| player(state, seat).is_some()),
    ))
    .with_children(|row| {
        let letter = LiveText::new(move |state| {
            player(state, seat).map_or_else(String::new, |player| initial(&player.name))
        });
        spawn_badge(row, seat, letter);
        row.spawn((
            LiveText::new(move |state| {
                // Next to the badge and "host, you", or "computer" and the button.
                let name = |player: &RoomPlayer| {
                    let width = if player.is_computer { 10.0 } else { 14.0 };
                    fonts::fit_width(&player.name, width)
                };
                player(state, seat).map_or_else(String::new, name)
            }),
            TextLayout::no_wrap(),
            theme::body_font(16.0),
            TextColor(theme::COLOR_TEXT_PRIMARY),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));
        row.spawn((
            LiveText::new(move |state| role(state, seat).to_owned()),
            TextLayout::no_wrap(),
            theme::body_font(13.0),
            TextColor(theme::COLOR_TEXT_SECONDARY),
        ));
        spawn_live_button(
            row,
            &format!("Remove {seat}"),
            LiveText::new(|_| "Remove".to_owned()),
            ButtonKind::Secondary,
            REMOVE_BUTTON_SIZE,
            ActionButton::new(move |state| actions::remove_computer(state, seat)),
        );
    });
}

fn role(state: &GamesState, seat: usize) -> &'static str {
    let (Some(room), Some(player)) = (&state.room, player(state, seat)) else {
        return "";
    };
    if player.is_computer {
        return "computer";
    }
    let is_host = room.host() == Some(player);
    match (is_host, player.id == state.id) {
        (true, true) => "host, you",
        (true, false) => "host",
        (false, true) => "you",
        (false, false) => "",
    }
}

/// What everyone is waiting for.
fn status(state: &GamesState) -> Option<String> {
    if state.is_offline {
        return Some("The connection was lost. Trying to get back...".to_owned());
    }
    let room = state.room.as_ref()?;
    Some(if room.players.len() < *PLAYERS_PER_GAME.start() {
        "Waiting for someone to join".to_owned()
    } else if is_host(state, room) {
        "Starting...".to_owned()
    } else {
        format!("Waiting for {} to start", room.host()?.name)
    })
}

#[cfg(test)]
mod tests;
