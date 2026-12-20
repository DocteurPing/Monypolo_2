use bevy::prelude::*;
use shared::board::Group;

// Core palette
pub const COLOR_BACKGROUND: Color = Color::srgb(0.09, 0.10, 0.13);
// The empty middle of the board, where the current turn is shown.
pub const COLOR_TABLE: Color = Color::srgb(0.12, 0.13, 0.17);
pub const COLOR_PANEL: Color = Color::srgb(0.15, 0.16, 0.20);
pub const COLOR_PANEL_BORDER: Color = Color::srgb(0.30, 0.32, 0.38);
pub const COLOR_TEXT_PRIMARY: Color = Color::srgb(0.95, 0.95, 0.97);
pub const COLOR_TEXT_SECONDARY: Color = Color::srgb(0.65, 0.67, 0.73);
pub const COLOR_ACCENT: Color = Color::srgb(0.85, 0.65, 0.13);
pub const COLOR_ACCENT_HOVER: Color = Color::srgb(0.95, 0.75, 0.25);
pub const COLOR_ACCENT_PRESSED: Color = Color::srgb(0.72, 0.54, 0.09);

// Semantic feedback colors
pub const COLOR_SUCCESS: Color = Color::srgb(0.30, 0.75, 0.40);
pub const COLOR_DANGER: Color = Color::srgb(0.80, 0.20, 0.20);
pub const COLOR_WARNING: Color = Color::srgb(0.90, 0.65, 0.15);
pub const COLOR_INFO: Color = Color::srgb(0.40, 0.55, 0.80);
// `COLOR_DANGER` is too dark to read as text on the background.
pub const COLOR_DANGER_TEXT: Color = Color::srgb(0.97, 0.48, 0.45);

// Board tile surfaces
pub const COLOR_TILE_DARK: Color = Color::srgb(0.20, 0.21, 0.24);
pub const COLOR_TILE_CHANCE: Color = Color::srgb(0.54, 0.34, 0.74);
pub const COLOR_TILE_UTILITY: Color = Color::srgb(0.28, 0.62, 0.61);
// Drawn at full tile size behind the (slightly inset) coloured face, so the
// leftover rim reads as a grout line separating neighbouring tiles.
pub const COLOR_TILE_GROUT: Color = Color::srgb(0.06, 0.07, 0.09);
pub const COLOR_HOUSE: Color = Color::srgb(0.36, 0.84, 0.42);
pub const COLOR_HOTEL: Color = Color::srgb(0.95, 0.30, 0.27);

pub const BUTTON_HOVERED: Color = Color::srgb(0.22, 0.23, 0.28);
pub const BUTTON_PRESSED: Color = Color::srgb(0.30, 0.32, 0.38);

const INK_ON_LIGHT: Color = Color::srgb(0.11, 0.11, 0.13);

/// Picks dark or light text depending on how bright the background is, so that
/// it stays readable on pale yellow as well as on dark blue.
pub fn ink_for(background: Color) -> Color {
    let luminance = background.to_linear().luminance();
    // Where dark and light text contrast equally with the background.
    if luminance > 0.2 {
        INK_ON_LIGHT
    } else {
        COLOR_TEXT_PRIMARY
    }
}

// Distinct flat colors for player tokens, sized beyond the current
// 2-player game so it isn't immediately limiting if that grows.
pub const PLAYER_COLORS: [Color; 6] = [
    Color::srgb(0.80, 0.20, 0.20), // red
    Color::srgb(0.25, 0.55, 0.90), // blue
    Color::srgb(0.30, 0.75, 0.40), // green
    Color::srgb(0.90, 0.65, 0.15), // amber
    Color::srgb(0.56, 0.31, 0.80), // purple
    Color::srgb(0.90, 0.45, 0.65), // pink
];

/// The color of the player in this seat.
pub fn player_color(seat: usize) -> Color {
    PLAYER_COLORS[seat % PLAYER_COLORS.len()]
}

/// The classic color of a set.
pub fn group_color(group: Group) -> Color {
    match group {
        Group::Brown => Color::srgb(0.35, 0.20, 0.13),
        Group::LightBlue => Color::srgb(0.53, 0.80, 0.92),
        Group::Pink => Color::srgb(0.88, 0.36, 0.64),
        Group::Orange => Color::srgb(0.90, 0.50, 0.15),
        Group::Red => Color::srgb(0.83, 0.14, 0.14),
        Group::Yellow => Color::srgb(0.95, 0.85, 0.20),
        Group::Green => Color::srgb(0.20, 0.60, 0.30),
        Group::DarkBlue => Color::srgb(0.10, 0.25, 0.55),
    }
}

// Spacing & radius scale
pub const SPACING_XS: f32 = 4.0;
pub const SPACING_SM: f32 = 8.0;
pub const SPACING_MD: f32 = 16.0;
pub const SPACING_LG: f32 = 24.0;
pub const SPACING_XL: f32 = 32.0;

pub const RADIUS_SM: f32 = 4.0;
pub const RADIUS_MD: f32 = 8.0;

pub fn heading_font(size: f32) -> TextFont {
    TextFont::from_font_size(size)
}

pub fn body_font(size: f32) -> TextFont {
    TextFont::from_font_size(size)
}

// The default padding/border a caller should use on its own `Node` when
// spawning a `panel_style()` container (kept separate from `Node` itself so
// callers remain free to set their own layout/position on that `Node`
// without colliding with a second `Node` in the same bundle). Give that same
// `Node` a `border_radius: theme::panel_radius()` field — `BorderRadius`
// lives on `Node` itself now rather than as its own component.
pub const PANEL_BORDER_WIDTH: f32 = 2.0;

pub fn panel_radius() -> BorderRadius {
    BorderRadius::all(Val::Px(RADIUS_MD))
}

// Background/border styling for a bordered, rounded panel. Combine with a
// caller-defined `Node` (padding: `UiRect::all(Val::Px(SPACING_MD))`,
// border: `UiRect::all(Val::Px(PANEL_BORDER_WIDTH))`,
// border_radius: `panel_radius()` is the standard look).
//
// A named `Bundle` struct rather than a plain tuple: Bevy's `Bundle` isn't
// implemented for tuples nested inside a larger tuple, so a helper meant to
// be combined with more components at the call site (`(panel_style(), Node
// {..}, SomeMarker)`) needs its own bundle type instead of returning one.
#[derive(Bundle)]
pub struct PanelStyle {
    pub background: BackgroundColor,
    pub border_color: BorderColor,
}

pub fn panel_style() -> PanelStyle {
    PanelStyle {
        background: BackgroundColor(COLOR_PANEL),
        border_color: BorderColor::all(COLOR_PANEL_BORDER),
    }
}

#[cfg(test)]
mod tests;
