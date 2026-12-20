use crate::communication::MessageSender;
use crate::game_state::{GamesState, Player};
use crate::screens::GameStateEnum;
use crate::tools::despawn_screen;
use crate::ui::buttons::button_system;
use crate::ui::scoreboard;
use crate::ui::{board_tile, theme, toast};
use crate::{communication, helpers};
use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::render::mesh::Mesh2d;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use bevy::tasks::AsyncComputeTaskPool;
use shared::action::{Action, PlayerAction, PlayerIdentifyData};
use shared::maps::map1::MAP1;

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

/// Tweens a player token's `Transform` from `start` to `end` over the
/// timer's duration, instead of snapping instantly to the new tile.
#[derive(Component)]
pub(crate) struct TokenMove {
    start: Vec3,
    end: Vec3,
    timer: Timer,
}

impl TokenMove {
    pub(crate) fn new(start: Vec3, end: Vec3) -> Self {
        TokenMove {
            start,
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
        transform.translation = token_move.start.lerp(token_move.end, t);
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
    app.add_systems(Startup, spawn_board)
        .add_systems(OnEnter(GameStateEnum::Game), game_setup)
        .add_systems(OnExit(GameStateEnum::Game), despawn_screen::<OnGameScreen>)
        // Network messages (starting with the Identify handshake) and toasts
        // (e.g. "Please enter a name") need to keep flowing regardless of
        // which screen is showing.
        .add_systems(
            Update,
            (
                communication::receive_message,
                toast::update_toasts,
                // The scoreboard can be built while still on the menu, so its
                // visibility has to be kept in sync outside the game screen too.
                scoreboard::hud_visibility_system,
            ),
        )
        // Everything else only makes sense once the game screen's HUD
        // entities actually exist, i.e. after `game_setup` has run.
        .add_systems(
            Update,
            (
                button_system,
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

/// Spawns the (static, always-the-same) board tiles once at startup rather
/// than on entering the game screen. `GamesState.board_entity` needs to be
/// populated as soon as the app launches: network messages (starting with
/// the Identify handshake) are processed regardless of which screen is
/// showing, and a later message like `Move` indexes into `board_entity`
/// directly. The menu screen fully covers the board with an opaque
/// background, so having it exist underneath from the start is invisible.
pub(crate) fn spawn_board(
    mut commands: Commands,
    mut games_state: ResMut<GamesState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let tile_meshes = board_tile::TileMeshes::new(&mut meshes);
    for (i, (col, row)) in generate_positions().iter().enumerate() {
        let x = (col - row) * (TILE_WIDTH / 2.0);
        let y = -(col + row) * (TILE_HEIGHT / 2.0);
        let tile_entity = board_tile::spawn_tile(
            &mut commands,
            &tile_meshes,
            &mut materials,
            i,
            &MAP1[i],
            Vec3::new(x, y, row + col),
        );
        games_state.board_entity.push(tile_entity);
    }
}

pub(crate) fn game_setup(mut commands: Commands) {
    spawn_waiting_overlay(&mut commands);
    scoreboard::spawn_hud(&mut commands);
}

/// Shows the waiting overlay only while the player list is still unknown.
///
/// This has to be driven off `GamesState` rather than despawned on receipt of
/// `GameStart`: the server puts a client in the waiting room as soon as it
/// *identifies* (the "Set Name" button), which is typically well before it
/// enters the game screen. So `GameStart` frequently arrives while the player
/// is still sitting on the menu, and any overlay spawned afterwards by
/// `game_setup` would never see the message that was supposed to remove it —
/// leaving that client stuck on "waiting for other players" forever.
fn update_waiting_overlay(
    games_state: Res<GamesState>,
    mut overlays: Query<&mut Node, With<WaitingOverlay>>,
) {
    let waiting = games_state.players.is_empty();
    for mut node in &mut overlays {
        node.display = if waiting { Display::Flex } else { Display::None };
    }
}

/// A full-screen "waiting for other players" overlay, shown while
/// `GamesState.players` is still empty (see `update_waiting_overlay`) —
/// otherwise the player would just see an empty board with no feedback that
/// anything is happening.
fn spawn_waiting_overlay(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(theme::COLOR_BACKGROUND),
            WaitingOverlay,
            OnGameScreen,
            Name::new("WaitingOverlay"),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new("Waiting for other players..."),
                theme::heading_font(28.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
            ));
        })
        .id()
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

pub(crate) fn convert_pos_to_coords(pos: usize) -> (f32, f32) {
    let positions = generate_positions();
    let x = (positions[pos].0 - positions[pos].1) * (TILE_WIDTH / 2.0);
    let y = -(positions[pos].0 + positions[pos].1) * (TILE_HEIGHT / 2.0) + TILE_HEIGHT / 2.0;
    (x, y)
}

pub(crate) fn spawn_players(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<ColorMaterial>,
    players_data: Vec<PlayerIdentifyData>,
    state: &mut GamesState,
) {
    let token_mesh = meshes.add(Circle::new(TOKEN_RADIUS));
    for (i, data) in players_data.iter().enumerate() {
        log::debug!("Spawning player {}", i);
        let color = theme::PLAYER_COLORS[i % theme::PLAYER_COLORS.len()];
        let initial = data
            .name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default();
        let pos = convert_pos_to_coords(0);
        let offset = token_offset(i);
        let player_entity = commands
            .spawn((
                Mesh2d(token_mesh.clone()),
                MeshMaterial2d(materials.add(color)),
                Transform::from_xyz(pos.0 + offset.x, pos.1 + offset.y, 32f32),
                Name::new(format!("Player_{}", i)),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Text2d::new(initial),
                    TextFont::from_font_size(14.0),
                    TextColor(theme::COLOR_TEXT_PRIMARY),
                    Transform::from_xyz(0.0, 0.0, 1.0),
                ));
            })
            .id();
        state.players.insert(
            data.id,
            Player {
                name: data.name.clone(),
                money: 1500,
                position: 0,
                is_in_jail: false,
                entity: player_entity,
                player_number: i,
                is_bankrupt: false,
            },
        );
    }
}

pub(crate) fn roll_dice(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    sender: Res<MessageSender>,
    games_state: Res<GamesState>,
) {
    if keyboard_input.just_pressed(KeyCode::Space)
        && games_state.player_turn == games_state.id
        && games_state.can_roll
    {
        log::debug!("Rolling dice");
        // Spawn a new async task to send the action
        let sender = sender.clone();
        let task_pool = AsyncComputeTaskPool::get();
        task_pool
            .spawn(async move {
                sender
                    .0
                    .send(PlayerAction {
                        action_type: Action::Roll,
                        data: None,
                    })
                    .await
                    .unwrap();
            })
            .detach();
    }
}

/// Marks the tile a property was just bought on with a small diamond in the
/// buyer's player color, so ownership stays visible at a glance without
/// disturbing the tile's own colour/name/price children.
pub(crate) fn mark_property_owner(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<ColorMaterial>,
    state: &GamesState,
) {
    let player = state.players.get(&state.player_turn).unwrap();
    let color = theme::PLAYER_COLORS[player.player_number % theme::PLAYER_COLORS.len()];
    let marker = meshes.add(board_tile::diamond_mesh(
        OWNERSHIP_MARKER_WIDTH,
        OWNERSHIP_MARKER_HEIGHT,
    ));
    commands
        .entity(state.board_entity[player.position])
        .with_children(|parent| {
            parent.spawn((
                Mesh2d(marker),
                MeshMaterial2d(materials.add(color)),
                Transform::from_xyz(0.0, TILE_HEIGHT / 4.0, 0.3),
                Name::new("OwnershipMarker"),
            ));
        });
}
