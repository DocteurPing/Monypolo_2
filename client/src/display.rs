//! Keeps the game running when the display it is on goes away.

use bevy::prelude::*;
use bevy::window::OnMonitor;

/// Bevy links every window to its monitor, and removes the window together with
/// the monitor: when the display turns off, a laptop is closed or a monitor is
/// unplugged. The game would then quit, as it has no window left, and the player
/// would lose their place. Nothing here needs the link, so it is cut whenever
/// Bevy makes it. The system itself keeps the window, and moves it if needed.
pub(crate) fn display_plugin(app: &mut App) {
    app.add_observer(unlink_window);
}

fn unlink_window(link: On<Insert, OnMonitor>, mut commands: Commands) {
    commands.entity(link.entity).try_remove::<OnMonitor>();
}

#[cfg(test)]
mod tests;
