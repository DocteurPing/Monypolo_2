//! Parts of the interface that follow the state of the game by themselves.

use crate::game_state::GamesState;
use crate::ui::buttons::{ActionButton, ButtonKind};
use bevy::prelude::*;

/// The size the interface is designed for. It is scaled to fit other sizes.
const DESIGN_SIZE: Vec2 = Vec2::new(1280.0, 720.0);

/// Something that is worked out from the state whenever it is drawn.
pub(crate) struct Live<T>(Box<dyn Fn(&GamesState) -> T + Send + Sync>);

impl<T> Live<T> {
    pub(crate) fn new(read: impl Fn(&GamesState) -> T + Send + Sync + 'static) -> Self {
        Live(Box::new(read))
    }

    pub(crate) fn get(&self, state: &GamesState) -> T {
        (self.0)(state)
    }
}

macro_rules! live_component {
    ($(#[$attribute:meta])* $name:ident($value:ty)) => {
        #[derive(Component)]
        $(#[$attribute])*
        pub(crate) struct $name(Live<$value>);

        impl $name {
            pub(crate) fn new(
                read: impl Fn(&GamesState) -> $value + Send + Sync + 'static,
            ) -> Self {
                $name(Live::new(read))
            }
        }
    };
}

live_component!(
    /// Shows a node only while the condition holds.
    ShownWhen(bool)
);
live_component!(
    /// Keeps a text equal to what the function returns.
    #[require(Text)]
    LiveText(String)
);
live_component!(
    #[require(Text)]
    LiveTextColor(Color)
);
live_component!(
    #[require(Node)]
    LiveBackground(Color)
);
live_component!(
    /// Keeps the look of a button, such as whether it is the one chosen.
    LiveKind(ButtonKind)
);

pub(crate) fn live_plugin(app: &mut App) {
    app.add_systems(Update, scale_to_fit).add_systems(
        // After the messages of this frame, so that nothing lags behind.
        PostUpdate,
        (update_visibility, update_texts, update_colors).before(bevy::ui::UiSystems::Prepare),
    );
}

fn show(node: &mut Mut<Node>, is_shown: bool) {
    let display = if is_shown {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
}

/// Buttons are hidden while what they do is impossible.
fn update_visibility(
    state: Res<GamesState>,
    mut nodes: Query<(&ShownWhen, &mut Node), Without<ActionButton>>,
    mut buttons: Query<(&ActionButton, &mut Node)>,
) {
    for (ShownWhen(is_shown), mut node) in &mut nodes {
        show(&mut node, is_shown.get(&state));
    }
    for (button, mut node) in &mut buttons {
        show(&mut node, button.action(&state).is_some());
    }
}

fn update_texts(state: Res<GamesState>, mut texts: Query<(&LiveText, &mut Text)>) {
    for (LiveText(content), mut text) in &mut texts {
        text.set_if_neq(Text(content.get(&state)));
    }
}

fn update_colors(
    state: Res<GamesState>,
    mut texts: Query<(&LiveTextColor, &mut TextColor)>,
    mut nodes: Query<(&LiveBackground, &mut BackgroundColor)>,
    mut kinds: Query<(&LiveKind, &mut ButtonKind)>,
) {
    for (LiveTextColor(color), mut text) in &mut texts {
        text.set_if_neq(TextColor(color.get(&state)));
    }
    for (LiveBackground(color), mut background) in &mut nodes {
        background.set_if_neq(BackgroundColor(color.get(&state)));
    }
    for (LiveKind(kind), mut current) in &mut kinds {
        current.set_if_neq(kind.get(&state));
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
