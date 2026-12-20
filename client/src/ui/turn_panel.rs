//! The middle of the board: whose turn it is, the dice, and what to do next.

use crate::game_state::GamesState;
use crate::ui::board_tile::tile_name;
use crate::ui::buttons::{spawn_button, ActionButton, ButtonKind};
use crate::ui::live::{LiveText, ShownWhen};
use crate::ui::theme;
use bevy::prelude::*;
use shared::protocol::{ClientMessage, GameSnapshot, Phase};
use std::time::Instant;

/// How long the dice tumble before they show what was rolled.
pub(crate) const DICE_SECONDS: f32 = 0.35;
const FACES_PER_SECOND: f32 = 16.0;

const DIE_SIZE: f32 = 46.0;
const PIP_SIZE: f32 = 9.0;
const BUTTON_SIZE: Vec2 = Vec2::new(170.0, 48.0);
const TIMER_WIDTH: f32 = 240.0;
/// From here on the timer is red.
const HURRY_SECONDS: f32 = 10.0;
/// The middle of the board is a bit below the middle of the window.
const BOARD_OFFSET: f32 = 26.0;

/// One of the seven places on a die where a pip can be.
#[derive(Component)]
pub(crate) struct Pip {
    /// The first or second die.
    die: usize,
    /// The faces that have a pip here.
    faces: &'static [u8],
}

/// Left, top (in fractions of the die), and the faces with a pip there.
const PIPS: [(f32, f32, &[u8]); 7] = [
    (0.25, 0.25, &[2, 3, 4, 5, 6]),
    (0.75, 0.25, &[4, 5, 6]),
    (0.25, 0.5, &[6]),
    (0.5, 0.5, &[1, 3, 5]),
    (0.75, 0.5, &[6]),
    (0.25, 0.75, &[4, 5, 6]),
    (0.75, 0.75, &[2, 3, 4, 5, 6]),
];

#[derive(Component)]
pub(crate) struct TimerBar;

pub(crate) fn spawn_turn_panel(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            padding: UiRect::top(Val::Px(BOARD_OFFSET)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        Name::new("TurnPanel"),
    ))
    .with_children(|panel| {
        panel.spawn((
            LiveText(|state| headline(state).unwrap_or_default()),
            theme::heading_font(26.0),
            TextColor(theme::COLOR_TEXT_PRIMARY),
        ));
        panel.spawn((
            LiveText(|state| detail(state).unwrap_or_default()),
            theme::body_font(15.0),
            TextColor(theme::COLOR_TEXT_SECONDARY),
            Node {
                margin: UiRect::top(Val::Px(theme::SPACING_XS)),
                ..default()
            },
        ));
        // These keep their height when they are empty, so that nothing jumps
        // around from turn to turn.
        panel
            .spawn(row(DIE_SIZE, theme::SPACING_MD))
            .with_children(spawn_dice);
        panel
            .spawn(row(BUTTON_SIZE.y, theme::SPACING_MD))
            .with_children(spawn_actions);
        panel
            .spawn(row(20.0, theme::SPACING_MD))
            .with_children(spawn_timer);
    });
}

fn row(height: f32, margin_top: f32) -> Node {
    Node {
        height: Val::Px(height),
        margin: UiRect::top(Val::Px(margin_top)),
        column_gap: Val::Px(theme::SPACING_SM),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn spawn_dice(dice: &mut ChildSpawnerCommands) {
    for die in 0..2 {
        dice.spawn((
            Node {
                width: Val::Px(DIE_SIZE),
                height: Val::Px(DIE_SIZE),
                border_radius: theme::panel_radius(),
                ..default()
            },
            BackgroundColor(theme::COLOR_TEXT_PRIMARY),
            ShownWhen(|state| state.last_dice.is_some()),
        ))
        .with_children(|face| {
            for (left, top, faces) in PIPS {
                face.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left * DIE_SIZE - PIP_SIZE / 2.0),
                        top: Val::Px(top * DIE_SIZE - PIP_SIZE / 2.0),
                        width: Val::Px(PIP_SIZE),
                        height: Val::Px(PIP_SIZE),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme::COLOR_BACKGROUND),
                    Pip { die, faces },
                ));
            }
        });
    }
}

fn spawn_actions(actions: &mut ChildSpawnerCommands) {
    type Action = (
        &'static str,
        ButtonKind,
        ClientMessage,
        fn(&GamesState) -> bool,
    );
    let all: [Action; 5] = [
        (
            "Roll (Space)",
            ButtonKind::Primary,
            ClientMessage::Roll,
            GamesState::can_roll,
        ),
        (
            "Buy (B)",
            ButtonKind::Primary,
            ClientMessage::Buy,
            GamesState::can_decide,
        ),
        (
            "Skip (N)",
            ButtonKind::Secondary,
            ClientMessage::Decline,
            GamesState::can_decide,
        ),
        (
            "Rematch",
            ButtonKind::Primary,
            ClientMessage::Rematch,
            |state| state.winner().is_some() && !state.is_alone(),
        ),
        (
            "Menu",
            ButtonKind::Secondary,
            ClientMessage::LeaveGame,
            |state| state.winner().is_some(),
        ),
    ];
    for (label, kind, message, is_shown) in all {
        // The wrapper is what gets hidden, as a button is a node of its own.
        actions
            .spawn((Node::default(), ShownWhen(is_shown)))
            .with_children(|wrapper| {
                spawn_button(wrapper, label, kind, BUTTON_SIZE, ActionButton(message));
            });
    }
}

fn spawn_timer(timer: &mut ChildSpawnerCommands) {
    timer
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(theme::SPACING_SM),
                ..default()
            },
            ShownWhen(|state| state.game.is_some() && state.winner().is_none()),
        ))
        .with_children(|timer| {
            timer
                .spawn((
                    Node {
                        width: Val::Px(TIMER_WIDTH),
                        height: Val::Px(4.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme::COLOR_PANEL_BORDER),
                ))
                .with_child((
                    Node {
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme::COLOR_ACCENT),
                    TimerBar,
                ));
            timer.spawn((
                LiveText(|state| format!("{:>2}s", state.time_left(Instant::now()).as_secs())),
                theme::body_font(13.0),
                TextColor(theme::COLOR_TEXT_SECONDARY),
            ));
        });
}

pub(crate) fn timer_system(
    state: Res<GamesState>,
    mut bars: Query<(&mut Node, &mut BackgroundColor), With<TimerBar>>,
) {
    let left = state.time_left(Instant::now()).as_secs_f32();
    let total = state.turn_length.as_secs_f32().max(1.0);
    for (mut node, mut color) in &mut bars {
        node.width = Val::Percent(100.0 * left / total);
        color.0 = if left < HURRY_SECONDS {
            theme::COLOR_DANGER
        } else {
            theme::COLOR_ACCENT
        };
    }
}

/// Shows the last roll, after letting the dice tumble for a moment.
pub(crate) fn dice_system(
    time: Res<Time>,
    state: Res<GamesState>,
    mut shown_roll: Local<usize>,
    mut tumbling: Local<f32>,
    mut pips: Query<(&Pip, &mut Visibility)>,
) {
    let Some((first, second)) = state.last_dice else {
        *shown_roll = 0; // A new game starts counting again.
        return;
    };
    if *shown_roll != state.rolls {
        *shown_roll = state.rolls;
        *tumbling = DICE_SECONDS;
    }
    *tumbling -= time.delta_secs();
    for (pip, mut visibility) in &mut pips {
        let face = if *tumbling > 0.0 {
            // Looks random enough for a third of a second.
            let step = (*tumbling * FACES_PER_SECOND) as usize;
            ((step * 4 + pip.die * 3) % 7 % 6) as u8 + 1
        } else {
            [first, second][pip.die]
        };
        visibility.set_if_neq(if pip.faces.contains(&face) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Whose turn it is, or what they have to decide.
fn headline(state: &GamesState) -> Option<String> {
    let game = state.game.as_ref()?;
    if let Some(winner) = state.winner() {
        return Some(if winner == state.id {
            "You win!".to_owned()
        } else {
            format!("{} wins!", game.player(winner)?.name)
        });
    }
    Some(if game.current_player != state.id {
        format!("{}'s turn", game.player(game.current_player)?.name)
    } else if game.phase == Phase::AwaitingBuyDecision {
        format!("Buy {}?", offered_tile(game)?.0)
    } else {
        "Your turn".to_owned()
    })
}

fn detail(state: &GamesState) -> Option<String> {
    let game = state.game.as_ref()?;
    let me = game.player(state.id)?;
    let current = game.player(game.current_player)?;
    if state.is_offline {
        return Some("The connection was lost. Trying to get back...".to_owned());
    }
    if state.winner().is_some() {
        return Some(match state.rematch {
            _ if state.is_alone() => "The other players have left".to_owned(),
            Some((ready, players)) if ready > 0 => {
                format!("{ready} of {players} players want a rematch")
            }
            _ => "Play again?".to_owned(),
        });
    }
    Some(match game.phase {
        _ if me.is_out => "You are bankrupt, but you can keep watching".to_owned(),
        Phase::AwaitingBuyDecision if current.id == me.id => {
            format!(
                "It costs ${}. You have ${}.",
                offered_tile(game)?.1,
                me.money
            )
        }
        _ if current.id == me.id && me.jail_turns > 0 => {
            "You are in jail. Roll a double to get out.".to_owned()
        }
        _ if current.id == me.id => "Roll the dice".to_owned(),
        _ if !current.is_connected => "They lost the connection".to_owned(),
        Phase::AwaitingBuyDecision => {
            format!("Thinking about buying {}", offered_tile(game)?.0)
        }
        _ => "About to roll the dice".to_owned(),
    })
}

/// The name and price of the tile the current player can buy.
fn offered_tile(game: &GameSnapshot) -> Option<(&str, u32)> {
    let position = game.player(game.current_player)?.position;
    let tile = game.board.get(position)?;
    Some((tile_name(tile), tile.price()?))
}
