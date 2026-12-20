use crate::game_state::GamesState;
use crate::screens::board::OnGameScreen;
use crate::screens::GameStateEnum;
use crate::ui::theme;
use bevy::prelude::*;
use uuid::Uuid;

const TRANSPARENT: Color = Color::srgba(0.0, 0.0, 0.0, 0.0);

/// HUD elements that may be spawned while the player is still on the menu
/// (the scoreboard is built when `GameStart` arrives, which can land before
/// the player has clicked "Join Game") and so need hiding until the game
/// screen is actually showing.
#[derive(Component)]
pub(crate) struct GameHud;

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

/// Spawns the full multi-player scoreboard panel. Called once the player
/// list is known (on `Action::GameStart`, alongside `spawn_players`).
pub(crate) fn spawn_player_panel(commands: &mut Commands, state: &GamesState) {
    let mut player_ids: Vec<Uuid> = state.players.keys().copied().collect();
    player_ids.sort();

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
            GameHud,
            OnGameScreen,
            Name::new("Scoreboard"),
        ))
        .with_children(|parent| {
            for id in player_ids {
                let player = &state.players[&id];
                let color = theme::PLAYER_COLORS[player.player_number % theme::PLAYER_COLORS.len()];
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
                            Text::new(format!("{} - ${}", player.name, player.money)),
                            theme::body_font(16.0),
                            TextColor(theme::COLOR_TEXT_PRIMARY),
                            ScoreboardRowText,
                        ));
                    });
            }
        });
}

/// Keeps `GameHud` elements hidden until the game screen is actually showing.
pub(crate) fn hud_visibility_system(
    state: Res<State<GameStateEnum>>,
    mut huds: Query<&mut Node, With<GameHud>>,
) {
    let in_game = *state.get() == GameStateEnum::Game;
    for mut node in &mut huds {
        node.display = if in_game { Display::Flex } else { Display::None };
    }
}

/// Updates each player row's label and highlights whoever's turn it is.
pub(crate) fn scoreboard_system(
    game: Res<GamesState>,
    mut rows: Query<(&ScoreboardRow, &Children, &mut BorderColor)>,
    mut texts: Query<&mut Text, With<ScoreboardRowText>>,
) {
    for (row, children, mut border_color) in &mut rows {
        let Some(player) = game.players.get(&row.0) else {
            continue;
        };
        let mut label = format!("{} - ${}", player.name, player.money);
        if player.is_bankrupt {
            label.push_str(" (bankrupt)");
        } else if player.is_in_jail {
            label.push_str(" (in jail)");
        }
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child) {
                text.0 = label.clone();
            }
        }
        *border_color = if game.player_turn == row.0 {
            BorderColor::all(theme::COLOR_ACCENT)
        } else {
            BorderColor::all(TRANSPARENT)
        };
    }
}

pub(crate) fn dice_readout_system(
    game: Res<GamesState>,
    mut text: Single<&mut Text, With<DiceReadoutText>>,
) {
    text.0 = match game.last_dice {
        Some((d1, d2)) => format!("Dice: {d1} + {d2} = {}", d1 + d2),
        None => String::new(),
    };
}

pub(crate) fn turn_banner_system(
    game: Res<GamesState>,
    mut text: Single<&mut Text, With<TurnBannerText>>,
) {
    text.0 = if game.player_turn == game.id {
        "Your turn - press SPACE to roll".to_owned()
    } else {
        match game.players.get(&game.player_turn) {
            Some(player) => format!("Waiting for {}...", player.name),
            None => String::new(),
        }
    };
}
