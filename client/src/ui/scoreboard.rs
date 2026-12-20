use crate::game_state::GamesState;
use crate::screens::board::OnGameScreen;
use crate::ui::theme;
use bevy::prelude::*;
use shared::protocol::{Phase, PlayerSnapshot};
use std::time::Instant;
use uuid::Uuid;

const TRANSPARENT: Color = Color::srgba(0.0, 0.0, 0.0, 0.0);

#[derive(Component)]
pub(crate) struct ScoreboardRow(pub(crate) Uuid);

#[derive(Component)]
pub(crate) struct ScoreboardRowText;

#[derive(Component)]
pub(crate) struct DiceReadoutText;

#[derive(Component)]
pub(crate) struct TurnBannerText;

/// Spawns the static HUD elements that don't depend on the player list
/// (dice readout, turn banner). Called once on entering the game screen.
pub(crate) fn spawn_hud(commands: &mut Commands) {
    commands.spawn((
        Text::new(""),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(theme::SPACING_MD),
            right: Val::Px(theme::SPACING_MD),
            ..default()
        },
        theme::body_font(20.0),
        TextColor(theme::COLOR_TEXT_PRIMARY),
        DiceReadoutText,
        OnGameScreen,
    ));

    commands.spawn((
        Text::new(""),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(theme::SPACING_MD),
            width: Val::Percent(100.0),
            ..default()
        },
        theme::heading_font(22.0),
        TextColor(theme::COLOR_ACCENT),
        TurnBannerText,
        OnGameScreen,
    ));
}

/// Spawns the full multi-player scoreboard panel, with players in turn order.
pub(crate) fn spawn_player_panel(commands: &mut Commands, players: &[PlayerSnapshot]) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(theme::SPACING_MD),
                left: Val::Px(theme::SPACING_MD),
                padding: UiRect::all(Val::Px(theme::SPACING_MD)),
                border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                border_radius: theme::panel_radius(),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(theme::SPACING_XS),
                ..default()
            },
            theme::panel_style(),
            OnGameScreen,
            Name::new("Scoreboard"),
        ))
        .with_children(|parent| {
            for (seat, player) in players.iter().enumerate() {
                let (id, color) = (player.id, theme::player_color(seat));
                parent
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(theme::SPACING_SM),
                            padding: UiRect::all(Val::Px(4.0)),
                            border: UiRect::all(Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
                            ..default()
                        },
                        BorderColor::all(TRANSPARENT),
                        ScoreboardRow(id),
                        Name::new(format!("ScoreboardRow_{id}")),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            Node {
                                width: Val::Px(14.0),
                                height: Val::Px(14.0),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                            BackgroundColor(color),
                        ));
                        row.spawn((
                            Text::new(player_label(player)),
                            theme::body_font(16.0),
                            TextColor(theme::COLOR_TEXT_PRIMARY),
                            ScoreboardRowText,
                        ));
                    });
            }
        })
        .id()
}

fn player_label(player: &PlayerSnapshot) -> String {
    let status = if player.is_out {
        " (out)"
    } else if !player.is_connected {
        " (offline)"
    } else if player.jail_turns > 0 {
        " (in jail)"
    } else {
        ""
    };
    format!("{} - ${}{status}", player.name, player.money)
}

/// Updates each player row's label and highlights whoever's turn it is.
pub(crate) fn scoreboard_system(
    state: Res<GamesState>,
    mut rows: Query<(&ScoreboardRow, &Children, &mut BorderColor)>,
    mut texts: Query<&mut Text, With<ScoreboardRowText>>,
) {
    let Some(game) = &state.game else {
        return;
    };
    for (row, children, mut border_color) in &mut rows {
        let Some(player) = game.player(row.0) else {
            continue;
        };
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child) {
                text.0 = player_label(player);
            }
        }
        *border_color = if game.current_player == row.0 {
            BorderColor::all(theme::COLOR_ACCENT)
        } else {
            BorderColor::all(TRANSPARENT)
        };
    }
}

pub(crate) fn dice_readout_system(
    state: Res<GamesState>,
    mut text: Single<&mut Text, With<DiceReadoutText>>,
) {
    text.0 = match state.last_dice {
        Some((d1, d2)) => format!("Dice: {d1} + {d2} = {}", d1 + d2),
        None => String::new(),
    };
}

pub(crate) fn turn_banner_system(
    state: Res<GamesState>,
    mut text: Single<&mut Text, With<TurnBannerText>>,
) {
    text.0 = turn_banner(&state, Instant::now()).unwrap_or_default();
}

/// Who the game is waiting for, and for how long.
fn turn_banner(state: &GamesState, now: Instant) -> Option<String> {
    let game = state.game.as_ref()?;
    let is_my_turn = game.current_player == state.id;
    let waiting_for = match game.phase {
        Phase::Over { .. } => return None,
        Phase::AwaitingRoll if is_my_turn => "Your turn - press SPACE to roll".to_owned(),
        Phase::AwaitingBuyDecision if is_my_turn => "Your turn - buy or skip?".to_owned(),
        _ => format!("Waiting for {}...", game.player(game.current_player)?.name),
    };
    let time_left = state.turn_ends_at?.saturating_duration_since(now);
    Some(format!("{waiting_for} ({}s)", time_left.as_secs()))
}
