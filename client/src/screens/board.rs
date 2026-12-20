use crate::communication::{receive_messages, MessageSender};
use crate::game_state::{GameUi, GamesState};
use crate::helpers;
use crate::screens::GameStateEnum;
use crate::tools::despawn_screen;
use crate::ui::{board_tile, buttons, scoreboard, theme, toast};
use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::render::mesh::Mesh2d;
use bevy::sprite_render::MeshMaterial2d;
use shared::board::Tile;
use shared::protocol::{ClientMessage, PlayerSnapshot};

pub(crate) const TILE_WIDTH: f32 = 110.0; // Width of an isometric tile
pub(crate) const TILE_HEIGHT: f32 = 63.0; // Height of an isometric tile
pub(crate) const GRID_SIZE: usize = 11; // Number of tiles along one edge (must be odd)

const TOKEN_RADIUS: f32 = 12.0;
const TOKEN_SPREAD: f32 = 16.0;
const OWNERSHIP_MARKER_WIDTH: f32 = 22.0;
const OWNERSHIP_MARKER_HEIGHT: f32 = 12.0;
const TOKEN_MOVE_SECONDS: f32 = 0.3;
const TILE_PULSE_SECONDS: f32 = 0.35;
const TILE_PULSE_MAGNITUDE: f32 = 0.15;

#[derive(Component)]
pub(crate) struct OnGameScreen;

#[derive(Component)]
struct WaitingOverlay;

#[derive(Component)]
struct WaitingText;

/// Tweens a player token's `Transform` from wherever it is to `end` over the
/// timer's duration, instead of snapping instantly to the new tile.
#[derive(Component)]
pub(crate) struct TokenMove {
    /// Set on the first frame of the move.
    start: Option<Vec3>,
    end: Vec3,
    timer: Timer,
}

impl TokenMove {
    pub(crate) fn to(end: Vec3) -> Self {
        TokenMove {
            start: None,
            end,
            timer: Timer::from_seconds(TOKEN_MOVE_SECONDS, TimerMode::Once),
        }
    }
}

/// A brief scale pulse on a tile, played when a player lands on it.
#[derive(Component)]
pub(crate) struct TilePulse {
    timer: Timer,
}

impl TilePulse {
    pub(crate) fn new() -> Self {
        TilePulse {
            timer: Timer::from_seconds(TILE_PULSE_SECONDS, TimerMode::Once),
        }
    }
}

fn animate_token_moves(
    time: Res<Time>,
    mut commands: Commands,
    mut tokens: Query<(Entity, &mut Transform, &mut TokenMove)>,
) {
    for (entity, mut transform, mut token_move) in &mut tokens {
        token_move.timer.tick(time.delta());
        let t = token_move.timer.fraction();
        let start = *token_move.start.get_or_insert(transform.translation);
        transform.translation = start.lerp(token_move.end, t);
        if token_move.timer.is_finished() {
            transform.translation = token_move.end;
            commands.entity(entity).remove::<TokenMove>();
        }
    }
}

fn animate_tile_pulses(
    time: Res<Time>,
    mut commands: Commands,
    mut tiles: Query<(Entity, &mut Transform, &mut TilePulse)>,
) {
    for (entity, mut transform, mut pulse) in &mut tiles {
        pulse.timer.tick(time.delta());
        let t = pulse.timer.fraction();
        let scale = 1.0 + TILE_PULSE_MAGNITUDE * (t * std::f32::consts::PI).sin();
        transform.scale = Vec3::splat(scale);
        if pulse.timer.is_finished() {
            transform.scale = Vec3::ONE;
            commands.entity(entity).remove::<TilePulse>();
        }
    }
}

pub fn game_plugin(app: &mut App) {
    app.add_systems(OnEnter(GameStateEnum::Game), game_setup)
        .add_systems(OnExit(GameStateEnum::Game), despawn_screen::<OnGameScreen>)
        // Network messages and toasts (e.g. "Please enter a name") need to keep
        // flowing regardless of which screen is showing.
        .add_systems(Update, (receive_messages, toast::update_toasts).chain())
        // Everything else only makes sense once the game screen's HUD
        // entities actually exist, i.e. after `game_setup` has run.
        .add_systems(
            Update,
            (
                buttons::action_button_system,
                buttons::rematch_text_system,
                scoreboard::scoreboard_system,
                scoreboard::dice_readout_system,
                scoreboard::turn_banner_system,
                update_waiting_overlay,
                roll_dice,
                animate_token_moves,
                animate_tile_pulses,
            )
                .run_if(in_state(GameStateEnum::Game)),
        );

    // Free camera pan/zoom is a debug aid only, not part of the shipped UX.
    #[cfg(debug_assertions)]
    app.add_systems(
        Update,
        helpers::camera::movement.run_if(in_state(GameStateEnum::Game)),
    );
}

/// Spawns the tiles of the board the server sent, and returns them in order.
pub(crate) fn spawn_board(board: &[Tile], ui: &mut GameUi) -> Vec<Entity> {
    let tile_meshes = board_tile::TileMeshes::new(&mut ui.meshes);
    let positions = generate_positions();
    if board.len() != positions.len() {
        log::error!(
            "The board has {} tiles, but {} can be shown",
            board.len(),
            positions.len()
        );
    }
    board
        .iter()
        .zip(positions)
        .enumerate()
        .map(|(i, (tile, (col, row)))| {
            let x = (col - row) * (TILE_WIDTH / 2.0);
            let y = -(col + row) * (TILE_HEIGHT / 2.0);
            board_tile::spawn_tile(
                &mut ui.commands,
                &tile_meshes,
                &mut ui.materials,
                i,
                tile,
                Vec3::new(x, y, row + col),
            )
        })
        .collect()
}

pub(crate) fn game_setup(mut commands: Commands) {
    spawn_waiting_overlay(&mut commands);
    scoreboard::spawn_hud(&mut commands);
}

/// Shows the waiting overlay until the game starts, and how many players are
/// still missing.
fn update_waiting_overlay(
    games_state: Res<GamesState>,
    mut overlays: Query<&mut Node, With<WaitingOverlay>>,
    mut texts: Query<&mut Text, With<WaitingText>>,
) {
    let is_waiting = games_state.game.is_none();
    for mut node in &mut overlays {
        node.display = if is_waiting {
            Display::Flex
        } else {
            Display::None
        };
    }
    for mut text in &mut texts {
        text.0 = match games_state.queue {
            Some((waiting, players)) => {
                format!("Waiting for other players... ({waiting} of {players})")
            }
            None => "Waiting for other players...".to_owned(),
        };
    }
}

/// A full-screen "waiting for other players" overlay, shown until the game
/// starts — otherwise the player would just see an empty screen with no
/// feedback that anything is happening.
fn spawn_waiting_overlay(commands: &mut Commands) {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: Val::Px(theme::SPACING_LG),
                ..default()
            },
            BackgroundColor(theme::COLOR_BACKGROUND),
            WaitingOverlay,
            OnGameScreen,
            Name::new("WaitingOverlay"),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new(""),
                theme::heading_font(28.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
                WaitingText,
            ));
            buttons::spawn_action_button(parent, "Cancel", ClientMessage::LeaveQueue);
        });
}

pub(crate) fn generate_positions() -> Vec<(f32, f32)> {
    let mut positions = Vec::new();
    for col in 0..GRID_SIZE {
        positions.push((col as f32, 0f32));
    }

    // Right column (top to bottom)
    for row in 1..GRID_SIZE {
        positions.push(((GRID_SIZE - 1) as f32, row as f32));
    }

    // Bottom row (right to left)
    for col in (0..GRID_SIZE - 1).rev() {
        positions.push((col as f32, (GRID_SIZE - 1) as f32));
    }

    // Left column (bottom to top)
    for row in (1..GRID_SIZE - 1).rev() {
        positions.push((0f32, row as f32));
    }
    positions
}

/// A small per-player offset so tokens sharing a tile (everyone starts on GO)
/// stay individually visible instead of perfectly overlapping. Spread around
/// an ellipse to match the isometric foreshortening.
pub(crate) fn token_offset(player_number: usize) -> Vec2 {
    let angle = std::f32::consts::TAU * player_number as f32 / theme::PLAYER_COLORS.len() as f32;
    Vec2::new(TOKEN_SPREAD * angle.cos(), TOKEN_SPREAD * 0.5 * angle.sin())
}

/// Where the token of the player in this seat stands on a tile.
pub(crate) fn token_position(seat: usize, position: usize) -> Vec3 {
    let positions = generate_positions();
    let (col, row) = positions[position % positions.len()];
    let x = (col - row) * (TILE_WIDTH / 2.0);
    let y = -(col + row) * (TILE_HEIGHT / 2.0) + TILE_HEIGHT / 2.0;
    let offset = token_offset(seat);
    Vec3::new(x + offset.x, y + offset.y, 32.0)
}

pub(crate) fn spawn_token(seat: usize, player: &PlayerSnapshot, ui: &mut GameUi) -> Entity {
    let initial = player
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    ui.commands
        .spawn((
            Mesh2d(ui.meshes.add(Circle::new(TOKEN_RADIUS))),
            MeshMaterial2d(ui.materials.add(theme::player_color(seat))),
            Transform::from_translation(token_position(seat, player.position)),
            Name::new(format!("Player_{seat}")),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text2d::new(initial),
                TextFont::from_font_size(14.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
                Transform::from_xyz(0.0, 0.0, 1.0),
            ));
        })
        .id()
}

pub(crate) fn roll_dice(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    sender: Res<MessageSender>,
    mut games_state: ResMut<GamesState>,
) {
    if keyboard_input.just_pressed(KeyCode::Space) && games_state.can_roll() {
        games_state.is_rolling = true;
        sender.send(ClientMessage::Roll);
    }
}

/// Marks a tile with a small diamond in its owner's player color, so ownership
/// stays visible at a glance without disturbing the tile's own
/// colour/name/price children.
pub(crate) fn spawn_owner_marker(tile: Entity, seat: usize, ui: &mut GameUi) -> Entity {
    let marker = board_tile::diamond_mesh(OWNERSHIP_MARKER_WIDTH, OWNERSHIP_MARKER_HEIGHT);
    ui.commands
        .spawn((
            Mesh2d(ui.meshes.add(marker)),
            MeshMaterial2d(ui.materials.add(theme::player_color(seat))),
            Transform::from_xyz(0.0, TILE_HEIGHT / 4.0, 0.3),
            Name::new("OwnershipMarker"),
            ChildOf(tile),
        ))
        .id()
}
