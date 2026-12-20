//! Parts of the interface that follow the state of the game by themselves.

use crate::game_state::GamesState;
use bevy::prelude::*;

/// The size the interface is designed for. It is scaled to fit other sizes.
const DESIGN_SIZE: Vec2 = Vec2::new(1280.0, 720.0);

/// Shows a node only while the condition holds.
#[derive(Component)]
pub(crate) struct ShownWhen(pub(crate) fn(&GamesState) -> bool);

/// Keeps a text equal to what the function returns.
#[derive(Component)]
#[require(Text)]
pub(crate) struct LiveText(pub(crate) fn(&GamesState) -> String);

pub(crate) fn live_plugin(app: &mut App) {
    app.add_systems(Update, scale_to_fit).add_systems(
        // After the messages of this frame, so that nothing lags behind.
        PostUpdate,
        (update_visibility, update_texts).before(bevy::ui::UiSystems::Prepare),
    );
}

fn update_visibility(state: Res<GamesState>, mut nodes: Query<(&ShownWhen, &mut Node)>) {
    for (ShownWhen(is_shown), mut node) in &mut nodes {
        let display = if is_shown(&state) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

fn update_texts(state: Res<GamesState>, mut texts: Query<(&LiveText, &mut Text)>) {
    for (LiveText(content), mut text) in &mut texts {
        text.set_if_neq(Text(content(&state)));
    }
}

/// Scales the interface along with the board, so that they never overlap.
fn scale_to_fit(cameras: Query<&Camera>, mut ui_scale: ResMut<UiScale>) {
    let Some(size) = cameras.iter().find_map(Camera::logical_viewport_size) else {
        return;
    };
    let scale = (size / DESIGN_SIZE).min_element();
    if scale > 0.0 && ui_scale.0 != scale {
        ui_scale.0 = scale;
    }
}
