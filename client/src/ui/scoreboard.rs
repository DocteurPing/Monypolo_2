//! The players, in turn order, in the top left corner.

use crate::game_state::GamesState;
use crate::ui::board_tile::initial;
use crate::ui::{fonts, theme};
use bevy::prelude::*;
use shared::protocol::{Phase, PlayerSnapshot, PLAYERS_PER_GAME};
use uuid::Uuid;

const PANEL_WIDTH: f32 = 290.0;
const BADGE_SIZE: f32 = 18.0;

/// The row of the player in this seat.
#[derive(Component)]
pub(crate) struct ScoreboardRow(usize);

#[derive(Component)]
pub(crate) struct ScoreboardCell {
    seat: usize,
    column: Column,
}

#[derive(Clone, Copy)]
enum Column {
    Initial,
    Name,
    /// Says who is a computer player.
    Computer,
    Status,
    Money,
}

/// Has a row for every seat. Those without a player stay hidden.
pub(crate) fn spawn_scoreboard(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(theme::SPACING_MD),
            left: Val::Px(theme::SPACING_MD),
            width: Val::Px(PANEL_WIDTH),
            padding: UiRect::all(Val::Px(6.0)),
            border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
            border_radius: theme::panel_radius(),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        theme::panel_style(),
        Name::new("Scoreboard"),
    ))
    .with_children(|panel| {
        for seat in 0..*PLAYERS_PER_GAME.end() {
            panel
                .spawn((
                    Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(theme::SPACING_SM),
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
                        ..default()
                    },
                    BorderColor::all(Color::NONE),
                    ScoreboardRow(seat),
                ))
                .with_children(|row| spawn_cells(row, seat));
        }
    });
}

/// Spawns a circle with the color of the player in this seat. `initial` is the
/// text in it.
pub(crate) fn spawn_badge(row: &mut ChildSpawnerCommands, seat: usize, initial: impl Bundle) {
    let color = theme::player_color(seat);
    row.spawn((
        Node {
            width: Val::Px(BADGE_SIZE),
            height: Val::Px(BADGE_SIZE),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(color),
    ))
    .with_child((
        theme::body_font(11.0),
        TextColor(theme::ink_for(color)),
        initial,
    ));
}

fn spawn_cells(row: &mut ChildSpawnerCommands, seat: usize) {
    let cell = |column| ScoreboardCell { seat, column };
    spawn_badge(row, seat, (Text::default(), cell(Column::Initial)));
    // Takes the space that the others leave, and cuts off what doesn't fit.
    row.spawn(Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        overflow: Overflow::clip(),
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|name| {
        name.spawn((
            Text::default(),
            TextLayout::no_wrap(),
            theme::body_font(14.0),
            TextColor(theme::COLOR_TEXT_PRIMARY),
            cell(Column::Name),
        ));
        name.spawn((
            Text::default(),
            TextLayout::no_wrap(),
            theme::body_font(11.0),
            TextColor(theme::COLOR_TEXT_SECONDARY),
            cell(Column::Computer),
        ));
    });
    for (column, font, color) in [
        (
            Column::Status,
            theme::body_font(12.0),
            theme::COLOR_TEXT_SECONDARY,
        ),
        (
            Column::Money,
            theme::strong_font(14.0),
            theme::COLOR_TEXT_PRIMARY,
        ),
    ] {
        row.spawn((
            Text::default(),
            TextLayout::no_wrap(),
            font,
            TextColor(color),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            cell(column),
        ));
    }
}

fn status(player: &PlayerSnapshot, phase: &Phase, me: Uuid) -> &'static str {
    let (leads, has_passed) = match phase {
        Phase::Auction { bidder, passed, .. } => {
            (*bidder == Some(player.id), passed.contains(&player.id))
        }
        _ => (false, false),
    };
    if player.is_out {
        "out"
    } else if leads {
        "leads"
    } else if has_passed {
        "passed"
    } else if !player.is_connected {
        "offline"
    } else if player.jail_turns > 0 {
        "in jail"
    } else if player.id == me {
        "you"
    } else {
        ""
    }
}

/// Fills in the rows, and highlights whoever's turn it is.
pub(crate) fn scoreboard_system(
    state: Res<GamesState>,
    mut rows: Query<(&ScoreboardRow, &mut Node, &mut BorderColor)>,
    mut cells: Query<(&ScoreboardCell, &mut Text, &mut TextColor)>,
) {
    let Some(game) = &state.game else {
        return;
    };
    for (ScoreboardRow(seat), mut node, mut border) in &mut rows {
        let player = game.players.get(*seat);
        node.display = if player.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        let is_current = player.is_some_and(|player| player.id == game.current_player);
        border.set_if_neq(BorderColor::all(if is_current {
            theme::COLOR_ACCENT
        } else {
            Color::NONE
        }));
    }
    for (cell, mut text, mut color) in &mut cells {
        let Some(player) = game.players.get(cell.seat) else {
            continue;
        };
        text.set_if_neq(Text(match cell.column {
            Column::Initial => initial(&player.name),
            // Next to the longest status and the most money.
            Column::Name if player.is_computer => fonts::fit_width(&player.name, 4.7),
            Column::Name => fonts::fit_width(&player.name, 9.0),
            Column::Computer if player.is_computer => "computer".to_owned(),
            Column::Computer => String::new(),
            Column::Status => status(player, &game.phase, state.id).to_owned(),
            Column::Money => format!("${}", player.money),
        }));
        if matches!(cell.column, Column::Name | Column::Money) {
            color.set_if_neq(TextColor(if player.is_out {
                theme::COLOR_TEXT_SECONDARY
            } else {
                theme::COLOR_TEXT_PRIMARY
            }));
        }
    }
}
