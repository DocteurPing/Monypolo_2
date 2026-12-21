//! The font of the interface.

use bevy::asset::AssetId;
use bevy::prelude::*;
use std::sync::OnceLock;
use ttf_parser::Face;

/// Inter is made for screens, and has the letters of names like "Émile". This
/// version has every weight, from thin to black.
const FONT: &[u8] = include_bytes!("../../assets/fonts/InterVariable.ttf");

/// How wide the text is in the interface font, in multiples of its size. That
/// is at the normal weight: heavier ones are a little wider.
pub(crate) fn em_width(text: &str) -> f32 {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    let face = FACE.get_or_init(|| Face::parse(FONT, 0).expect("the font is valid"));
    let units: u32 = text
        .chars()
        .map(|letter| {
            let glyph = face.glyph_index(letter).unwrap_or_default();
            u32::from(face.glyph_hor_advance(glyph).unwrap_or(0))
        })
        .sum();
    units as f32 / f32::from(face.units_per_em())
}

/// The text, or as much of its start as fits in this width (in multiples of
/// the font size) with an ellipsis.
pub(crate) fn fit_width(text: &str, width: f32) -> String {
    if em_width(text) <= width {
        return text.to_owned();
    }
    let mut start = String::new();
    for letter in text.chars() {
        start.push(letter);
        if em_width(&format!("{}…", start.trim_end())) > width {
            start.pop();
            break;
        }
    }
    format!("{}…", start.trim_end())
}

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
