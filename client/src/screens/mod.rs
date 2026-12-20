use bevy::camera::ScalingMode;
use bevy::prelude::*;

pub mod board;
pub mod menu;

// Enum that will be used as a global state for the game
#[derive(Clone, Copy, Default, Eq, PartialEq, Debug, Hash, States)]
pub(crate) enum GameStateEnum {
    #[default]
    Menu,
    Game,
}

/// Shows the whole board, whatever the size of the window.
pub(crate) fn add_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width: board::VIEW_SIZE.x,
                min_height: board::VIEW_SIZE.y,
            },
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_translation(board::VIEW_CENTER.extend(100.0)),
    ));
}
