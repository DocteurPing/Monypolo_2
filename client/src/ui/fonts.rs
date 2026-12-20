//! The font of the interface.

use bevy::asset::AssetId;
use bevy::prelude::*;

/// Bevy's own default font is this one without any letter outside of ASCII,
/// so names like "Émile" need the complete version.
const FONT: &[u8] = include_bytes!("../../assets/fonts/FiraMono-Medium.ttf");

/// Replaces the default font, which every text uses. Has to be added after
/// Bevy's text plugin.
pub(crate) fn font_plugin(app: &mut App) {
    app.world_mut()
        .resource_mut::<Assets<Font>>()
        .insert(AssetId::default(), Font::from_bytes(FONT.to_vec()))
        .expect("the default font can always be replaced");
}

#[cfg(test)]
mod tests;
