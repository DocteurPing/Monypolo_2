use crate::communication::receive_messages;
use crate::game_state::{GameUi, GamesState};
use crate::screens::GameStateEnum;
use crate::tools::despawn_screen;
use crate::ui::board_tile::{self, board_text, house_mesh, initial, TileEntity};
use crate::ui::buttons::{
    self, spawn_button, spawn_live_button, ActionButton, ButtonKind, LeaveButton,
};
use crate::ui::live::{LiveText, ShownWhen};
use crate::ui::{event_log, room_panel, scoreboard, sounds, theme, tile_card, toast, turn_panel};
use bevy::prelude::*;
use bevy::sprite_render::MeshMaterial2d;
use shared::board::{Tile, HOTEL};
use shared::protocol::{ClientMessage, PlayerSnapshot};

pub(crate) const TILE_WIDTH: f32 = 110.0; // Width of an isometric tile
pub(crate) const TILE_HEIGHT: f32 = 63.0; // Height of an isometric tile
pub(crate) const GRID_SIZE: usize = 11; // Number of tiles along one edge (must be odd)

/// The part of the world that has to be visible: the board, a margin, and the
/// tokens that stick out at the top.
pub(crate) const VIEW_SIZE: Vec2 = Vec2::new(1280.0, 760.0);
pub(crate) const VIEW_CENTER: Vec2 = Vec2::new(0.0, BOARD_CENTER.y + 14.0);
const BOARD_CENTER: Vec2 = Vec2::new(0.0, (1.0 - GRID_SIZE as f32) / 2.0 * TILE_HEIGHT);

const TOKEN_RADIUS: f32 = 11.0;
/// How many light rays fan out from the middle of the board. A multiple of 8,
/// so that the corners of the diamond are between two rays.
const RAYS: u32 = 48;
/// How high the head of a token is above the spot it marks.
const TOKEN_HEIGHT: f32 = 24.0;
/// Where on a tile a token stands, so that it doesn't cover the name.
const TOKEN_SPOT: Vec2 = Vec2::new(0.0, 13.0);
/// Where tokens on the same tile stand around that spot, by how many there are.
/// Those in a second row can be seen between the ones in front of them.
const TOKEN_GROUPS: [&[Vec2]; 6] = [
    &[Vec2::ZERO],
    &[Vec2::new(-12.0, 0.0), Vec2::new(12.0, 0.0)],
    &[Vec2::new(-24.0, 0.0), Vec2::ZERO, Vec2::new(24.0, 0.0)],
    &[
        Vec2::new(-27.0, 0.0),
        Vec2::new(-9.0, 0.0),
        Vec2::new(9.0, 0.0),
        Vec2::new(27.0, 0.0),
    ],
    &[
        Vec2::new(-18.0, -6.0),
        Vec2::new(0.0, -6.0),
        Vec2::new(18.0, -6.0),
        Vec2::new(-9.0, 12.0),
        Vec2::new(9.0, 12.0),
    ],
    &[
        Vec2::new(-27.0, -6.0),
        Vec2::new(-9.0, -6.0),
        Vec2::new(9.0, -6.0),
        Vec2::new(27.0, -6.0),
        Vec2::new(-18.0, 12.0),
        Vec2::new(18.0, 12.0),
    ],
];
/// Seconds a token takes to walk one tile.
const TOKEN_STEP_SECONDS: f32 = 0.13;
const TOKEN_HOP: f32 = 7.0;
/// Seconds to get to a tile that isn't reached on foot, like the jail.
const TOKEN_JUMP_SECONDS: f32 = 0.5;
/// Seconds to make room for another token.
const TOKEN_SHIFT_SECONDS: f32 = 0.2;
/// The most that two dice can show.
const LONGEST_WALK: usize = 12;
const OWNER_BADGE_RADIUS: f32 = 8.5;
const OWNER_BADGE_Y: f32 = -13.0;
/// Houses stand above the name of a tile, where there is nothing else.
const HOUSES_Y: f32 = 17.0;
const HOUSE_SIZE: f32 = 9.0;
const HOUSE_SPACING: f32 = 11.0;
const HOTEL_SIZE: f32 = 12.0;
const TILE_PULSE_SECONDS: f32 = 0.35;
const TILE_PULSE_MAGNITUDE: f32 = 0.15;

#[derive(Component)]
pub(crate) struct OnGameScreen;

/// Moves a player's token from wherever it is along a path, once the dice have
/// stopped tumbling.
#[derive(Component)]
pub(crate) struct TokenMove {
    /// Set on the first frame of the move.
    start: Option<Vec3>,
    path: Vec<Vec3>,
    step_seconds: f32,
    /// How high the token jumps on every step.
    hop: f32,
    elapsed: f32,
}

impl TokenMove {
    /// From one tile to another, ending at `spot`. Walks over every tile in
    /// between, unless the dice can't have taken the player that far.
    pub(crate) fn between(from: usize, to: usize, spot: Vec3) -> Self {
        let positions = generate_positions();
        let steps = (to + positions.len() - from) % positions.len();
        let is_walk = steps <= LONGEST_WALK;
        let mut path = Vec::new();
        if is_walk {
            path.extend((1..steps).map(|step| {
                let (col, row) = positions[(from + step) % positions.len()];
                (tile_center(col, row) + TOKEN_SPOT).extend(spot.z)
            }));
        }
        path.push(spot);
        TokenMove {
            start: None,
            path,
            step_seconds: if is_walk {
                TOKEN_STEP_SECONDS
            } else {
                TOKEN_JUMP_SECONDS
            },
            hop: TOKEN_HOP,
            elapsed: -turn_panel::DICE_SECONDS,
        }
    }

    /// To another spot on the same tile.
    pub(crate) fn within_tile(spot: Vec3) -> Self {
        TokenMove {
            start: None,
            path: vec![spot],
            step_seconds: TOKEN_SHIFT_SECONDS,
            hop: 0.0,
            elapsed: 0.0,
        }
    }

    /// Seconds until the token arrives.
    pub(crate) fn duration(&self) -> f32 {
        self.path.len() as f32 * self.step_seconds - self.elapsed
    }

    /// Where the token is now, or `None` once it has arrived.
    fn position(&self, start: Vec3) -> Option<Vec3> {
        let progress = self.elapsed.max(0.0) / self.step_seconds;
        let step = progress as usize;
        let to = *self.path.get(step)?;
        let from = step.checked_sub(1).map_or(start, |i| self.path[i]);
        let t = progress.fract();
        let hop = self.hop * (t * std::f32::consts::PI).sin();
        Some(from.lerp(to, t * t * (3.0 - 2.0 * t)) + Vec3::Y * hop)
    }
}

/// A brief scale pulse on a tile, played when a player lands on it.
#[derive(Component)]
pub(crate) struct TilePulse {
    /// Negative until the pulse starts.
    elapsed: f32,
}

impl TilePulse {
    pub(crate) fn after(seconds: f32) -> Self {
        TilePulse { elapsed: -seconds }
    }
}

fn animate_token_moves(
    time: Res<Time>,
    mut commands: Commands,
    mut tokens: Query<(Entity, &mut Transform, &mut TokenMove)>,
) {
    for (entity, mut transform, mut token_move) in &mut tokens {
        token_move.elapsed += time.delta_secs();
        let start = *token_move.start.get_or_insert(transform.translation);
        transform.translation = token_move.position(start).unwrap_or_else(|| {
            commands.entity(entity).remove::<TokenMove>();
            token_move.path.last().copied().unwrap_or(start)
        });
    }
}

fn animate_tile_pulses(
    time: Res<Time>,
    mut commands: Commands,
    mut tiles: Query<(Entity, &mut Transform, &mut TilePulse)>,
) {
    for (entity, mut transform, mut pulse) in &mut tiles {
        pulse.elapsed += time.delta_secs();
        let t = (pulse.elapsed / TILE_PULSE_SECONDS).clamp(0.0, 1.0);
        let scale = 1.0 + TILE_PULSE_MAGNITUDE * (t * std::f32::consts::PI).sin();
        transform.scale = Vec3::splat(scale);
        if t == 1.0 {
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
                (
                    buttons::action_button_system,
                    buttons::action_key_system,
                    buttons::leave_button_system,
                    (tile_card::hover_system, tile_card::tile_click_system).chain(),
                ),
                (
                    scoreboard::scoreboard_system,
                    event_log::event_log_system,
                    board_tile::highlight_system,
                    turn_panel::dice_system,
                    turn_panel::timer_system,
                    animate_token_moves,
                    animate_tile_pulses,
                ),
            )
                .chain()
                .after(receive_messages)
                .run_if(in_state(GameStateEnum::Game)),
        );

    app.add_systems(
        PostUpdate,
        event_log::fit_log_system
            .after(bevy::ui::UiSystems::Layout)
            .run_if(in_state(GameStateEnum::Game)),
    );

    // Free camera pan/zoom is a debug aid only, not part of the shipped UX.
    #[cfg(debug_assertions)]
    app.add_systems(
        Update,
        crate::helpers::camera::movement.run_if(in_state(GameStateEnum::Game)),
    );
}

/// Spawns the entity that everything on the board is a child of, along with
/// the table in the middle.
pub(crate) fn spawn_board_root(ui: &mut GameUi) -> Entity {
    let inner_tiles = (GRID_SIZE - 2) as f32;
    let table = board_tile::diamond_mesh(inner_tiles * TILE_WIDTH, inner_tiles * TILE_HEIGHT);
    let table = (
        Mesh2d(ui.meshes.add(table)),
        MeshMaterial2d(ui.materials.add(theme::COLOR_TABLE)),
        Transform::from_translation(BOARD_CENTER.extend(-1.0)),
    );
    let (width, height) = (inner_tiles * TILE_WIDTH, inner_tiles * TILE_HEIGHT);
    let rays = (
        Mesh2d(
            ui.meshes
                .add(board_tile::sunburst_mesh(width, height, RAYS)),
        ),
        MeshMaterial2d(ui.materials.add(theme::COLOR_TABLE_RAY)),
        Transform::from_translation(BOARD_CENTER.extend(-0.95)),
    );
    let inset = TILE_HEIGHT * 0.3;
    let frame = board_tile::diamond_ring_mesh(
        width - 2.0 * inset * TILE_WIDTH / TILE_HEIGHT,
        height - 2.0 * inset,
        1.5,
    );
    let frame = (
        Mesh2d(ui.meshes.add(frame)),
        MeshMaterial2d(ui.materials.add(theme::COLOR_DECO_LINE)),
        Transform::from_translation(BOARD_CENTER.extend(-0.9)),
    );
    ui.commands
        .spawn((
            Transform::default(),
            Visibility::default(),
            Name::new("Board"),
        ))
        .with_child(table)
        .with_child(rays)
        .with_child(frame)
        .id()
}

/// Spawns the tiles of the board the server sent, and returns them in order.
pub(crate) fn spawn_tiles(root: Entity, board: &[Tile], ui: &mut GameUi) -> Vec<TileEntity> {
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
            board_tile::spawn_tile(
                &mut ui.commands,
                &tile_meshes,
                &mut ui.materials,
                i,
                tile,
                tile_center(col, row).extend(row + col),
                root,
            )
        })
        .collect()
}

/// Spawns everything on the game screen except for the board, which is only
/// known once the game starts.
pub(crate) fn game_setup(mut commands: Commands) {
    spawn_waiting_screen(&mut commands);
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            ShownWhen::new(|state| state.game.is_some()),
            OnGameScreen,
            Name::new("Hud"),
        ))
        .with_children(|hud| {
            turn_panel::spawn_turn_panel(hud);
            scoreboard::spawn_scoreboard(hud);
            event_log::spawn_event_log(hud);
            tile_card::spawn_tile_card(hud);
            hud.spawn(theme::corner()).with_children(|corner| {
                sounds::spawn_mute_button(corner, " (V)");
                // Once the game is over, there is a button in the turn panel.
                corner
                    .spawn((
                        Node::default(),
                        ShownWhen::new(|state| state.winner().is_none()),
                    ))
                    .with_children(|slot| {
                        let size = Vec2::new(160.0, 40.0);
                        let behavior = LeaveButton::default();
                        spawn_button(slot, "Leave", ButtonKind::Secondary, size, behavior);
                    });
            });
        });
}

/// Covers the screen until enough players have joined.
fn spawn_waiting_screen(commands: &mut Commands) {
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
            ShownWhen::new(|state| state.game.is_none()),
            OnGameScreen,
            Name::new("WaitingScreen"),
        ))
        .with_children(|parent| {
            theme::spawn_wordmark(parent, 32.0);
            room_panel::spawn_room_panel(parent);
            parent.spawn((
                LiveText::new(waiting_text),
                theme::heading_font(28.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
                ShownWhen::new(|state| state.room.is_none()),
            ));
            // The others in a private game can go on without this player.
            let label = LiveText::new(|state| {
                let label = if state.room.is_some() {
                    "Leave"
                } else {
                    "Cancel"
                };
                label.to_owned()
            });
            let cancel = ActionButton::sending(ClientMessage::StopWaiting);
            let size = Vec2::new(170.0, 48.0);
            let kind = ButtonKind::Secondary;
            spawn_live_button(parent, "Cancel", label, kind, size, cancel);
            parent
                .spawn(theme::corner())
                .with_children(|corner| sounds::spawn_mute_button(corner, " (V)"));
        });
}

fn waiting_text(state: &GamesState) -> String {
    match state.queue {
        Some((waiting, players)) => {
            format!("Waiting for other players... ({waiting} of {players})")
        }
        None => "Waiting for other players...".to_owned(),
    }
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

/// Where the middle of a tile is in the world.
fn tile_center(col: f32, row: f32) -> Vec2 {
    Vec2::new(
        (col - row) * (TILE_WIDTH / 2.0),
        -(col + row) * (TILE_HEIGHT / 2.0),
    )
}

/// The tile at a point in the world, if there is one.
pub(crate) fn tile_at(point: Vec2) -> Option<usize> {
    let difference = point.x / (TILE_WIDTH / 2.0);
    let sum = -point.y / (TILE_HEIGHT / 2.0);
    let col = ((sum + difference) / 2.0).round();
    let row = ((sum - difference) / 2.0).round();
    generate_positions()
        .iter()
        .position(|&tile| tile == (col, row))
}

/// The spot that every player's token marks, in the order of the players.
/// Those on the same tile stand next to each other.
pub(crate) fn token_spots(players: &[PlayerSnapshot]) -> Vec<Vec3> {
    let positions = generate_positions();
    players
        .iter()
        .enumerate()
        .map(|(seat, player)| {
            let is_here = |other: &&PlayerSnapshot| other.position == player.position;
            let count = players.iter().filter(is_here).count();
            let index = players[..seat].iter().filter(is_here).count();
            let group = TOKEN_GROUPS[count.min(TOKEN_GROUPS.len()) - 1];
            let offset = group[index % group.len()];
            let (col, row) = positions[player.position % positions.len()];
            // Tokens further down on the screen are in front.
            let depth = 31.0 + 2.0 * (col + row) - offset.y * 0.07 + index as f32 * 0.1;
            (tile_center(col, row) + TOKEN_SPOT + offset).extend(depth)
        })
        .collect()
}

/// Spawns a pin with the player's color and initial, standing on their tile.
pub(crate) fn spawn_token(
    root: Entity,
    seat: usize,
    player: &PlayerSnapshot,
    spot: Vec3,
    ui: &mut GameUi,
) -> Entity {
    let color = theme::player_color(seat);
    let outline = ui.materials.add(theme::COLOR_TILE_GROUT);
    let fill = ui.materials.add(color);
    let shadow = ui.materials.add(Color::srgba(0.0, 0.0, 0.0, 0.4));
    let head = Vec2::new(0.0, TOKEN_HEIGHT);
    let pin = |size: f32| {
        let half_width = (TOKEN_RADIUS + size) * 0.75;
        Triangle2d::new(
            Vec2::new(-half_width, TOKEN_HEIGHT - TOKEN_RADIUS * 0.6),
            Vec2::new(0.0, -size),
            Vec2::new(half_width, TOKEN_HEIGHT - TOKEN_RADIUS * 0.6),
        )
    };
    let shapes = [
        (
            ui.meshes.add(Ellipse::new(9.0, 4.0)),
            shadow,
            Vec3::new(0.0, 0.0, 0.0),
        ),
        (
            ui.meshes.add(Circle::new(TOKEN_RADIUS + 2.0)),
            outline.clone(),
            head.extend(0.01),
        ),
        (ui.meshes.add(pin(2.0)), outline, Vec3::Z * 0.01),
        (
            ui.meshes.add(Circle::new(TOKEN_RADIUS)),
            fill.clone(),
            head.extend(0.02),
        ),
        (ui.meshes.add(pin(0.0)), fill, Vec3::Z * 0.02),
    ];
    ui.commands
        .spawn((
            Transform::from_translation(spot),
            Visibility::default(),
            Name::new(format!("Player_{seat}")),
            ChildOf(root),
        ))
        .with_children(|token| {
            for (mesh, material, position) in shapes {
                token.spawn((
                    Mesh2d(mesh),
                    MeshMaterial2d(material),
                    Transform::from_translation(position),
                ));
            }
            let ink = theme::ink_for(color);
            token.spawn(board_text(
                initial(&player.name),
                14.0,
                ink,
                head.extend(0.03),
            ));
        })
        .id()
}

/// What the marker of an owner shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OwnerMark {
    pub(crate) seat: usize,
    pub(crate) houses: u8,
    pub(crate) is_mortgaged: bool,
}

/// Marks a tile with its owner's color and initial, like on their token. It
/// takes the place of the price. If the tile is mortgaged, only the rim has the
/// color. The houses are part of the marker.
pub(crate) fn spawn_owner_marker(
    tile: Entity,
    mark: OwnerMark,
    owner: &PlayerSnapshot,
    ui: &mut GameUi,
) -> Entity {
    let color = theme::player_color(mark.seat);
    let (rim, fill, ink) = if mark.is_mortgaged {
        (color, theme::COLOR_TILE_GROUT, theme::COLOR_TEXT_PRIMARY)
    } else {
        (theme::COLOR_TILE_GROUT, color, theme::ink_for(color))
    };
    let badge = (
        Mesh2d(ui.meshes.add(Circle::new(OWNER_BADGE_RADIUS))),
        MeshMaterial2d(ui.materials.add(fill)),
        Transform::from_xyz(0.0, 0.0, 0.1),
    );
    let letter = board_text(initial(&owner.name), 11.0, ink, Vec3::Z * 0.2);
    // Dims the whole tile: it earns nothing while it is mortgaged.
    let veil = mark.is_mortgaged.then(|| {
        let size = board_tile::face_size();
        (
            Mesh2d(ui.meshes.add(board_tile::diamond_mesh(size.x, size.y))),
            MeshMaterial2d(ui.materials.add(theme::COLOR_TILE_GROUT.with_alpha(0.6))),
            Transform::from_xyz(0.0, -OWNER_BADGE_Y, -0.05),
            Name::new("Mortgaged"),
        )
    });
    let marker = ui
        .commands
        .spawn((
            Mesh2d(ui.meshes.add(Circle::new(OWNER_BADGE_RADIUS + 1.5))),
            MeshMaterial2d(ui.materials.add(rim)),
            Transform::from_xyz(0.0, OWNER_BADGE_Y, 0.3),
            Name::new("OwnershipMarker"),
            ChildOf(tile),
        ))
        .with_child(badge)
        .with_child(letter)
        .id();
    if let Some(veil) = veil {
        ui.commands.spawn((veil, ChildOf(marker)));
    }
    if mark.houses > 0 {
        spawn_houses(marker, mark.houses, ui);
    }
    marker
}

fn spawn_houses(marker: Entity, houses: u8, ui: &mut GameUi) {
    let (count, size, color, name) = if houses >= HOTEL {
        (1, HOTEL_SIZE, theme::COLOR_HOTEL, "Hotel")
    } else {
        (houses, HOUSE_SIZE, theme::COLOR_HOUSE, "House")
    };
    let outline = ui.meshes.add(house_mesh(size + 3.5));
    let outline_color = ui.materials.add(theme::COLOR_TILE_GROUT);
    let house = ui.meshes.add(house_mesh(size));
    let house_color = ui.materials.add(color);
    for index in 0..count {
        let x = (f32::from(index) - f32::from(count - 1) / 2.0) * HOUSE_SPACING;
        ui.commands
            .spawn((
                Mesh2d(outline.clone()),
                MeshMaterial2d(outline_color.clone()),
                Transform::from_xyz(x, HOUSES_Y - OWNER_BADGE_Y, 0.1 + f32::from(index) * 0.01),
                Name::new(name),
                ChildOf(marker),
            ))
            .with_child((
                Mesh2d(house.clone()),
                MeshMaterial2d(house_color.clone()),
                Transform::from_xyz(0.0, 0.0, 0.005),
            ));
    }
}

#[cfg(test)]
mod tests;
