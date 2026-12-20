//! A look behind the scenes for developers. Players don't get it: release builds
//! leave this module out.

use bevy::input::common_conditions::input_toggle_active;
use bevy::prelude::*;
use bevy_inspector_egui::bevy_egui::EguiPlugin;
use bevy_inspector_egui::quick::WorldInspectorPlugin;

/// Shows all entities and resources once Escape is pressed.
pub(crate) fn inspector_plugin(app: &mut App) {
    app.add_plugins((
        EguiPlugin::default(),
        WorldInspectorPlugin::default().run_if(input_toggle_active(false, KeyCode::Escape)),
    ));
}
