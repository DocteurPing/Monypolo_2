use bevy::prelude::*;

// Core palette
pub const COLOR_BACKGROUND: Color = Color::srgb(0.09, 0.10, 0.13);
pub const COLOR_PANEL: Color = Color::srgb(0.15, 0.16, 0.20);
pub const COLOR_PANEL_BORDER: Color = Color::srgb(0.30, 0.32, 0.38);
pub const COLOR_TEXT_PRIMARY: Color = Color::srgb(0.95, 0.95, 0.97);
pub const COLOR_TEXT_SECONDARY: Color = Color::srgb(0.65, 0.67, 0.73);
pub const COLOR_ACCENT: Color = Color::srgb(0.85, 0.65, 0.13);
pub const COLOR_ACCENT_HOVER: Color = Color::srgb(0.95, 0.75, 0.25);

// Semantic feedback colors
pub const COLOR_SUCCESS: Color = Color::srgb(0.30, 0.75, 0.40);
pub const COLOR_DANGER: Color = Color::srgb(0.85, 0.25, 0.25);
pub const COLOR_WARNING: Color = Color::srgb(0.90, 0.65, 0.15);
pub const COLOR_INFO: Color = Color::srgb(0.40, 0.55, 0.80);

// Board tile surfaces
pub const COLOR_TILE_NEUTRAL: Color = Color::srgb(0.88, 0.86, 0.80);
pub const COLOR_TILE_DARK: Color = Color::srgb(0.20, 0.21, 0.24);
// Drawn at full tile size behind the (slightly inset) coloured face, so the
// leftover rim reads as a grout line separating neighbouring tiles.
pub const COLOR_TILE_GROUT: Color = Color::srgb(0.06, 0.07, 0.09);

// Button interaction states
pub const BUTTON_NORMAL: Color = COLOR_PANEL;
pub const BUTTON_HOVERED: Color = Color::srgb(0.22, 0.23, 0.28);
pub const BUTTON_PRESSED: Color = COLOR_ACCENT;

// Distinct flat colors for player tokens, sized beyond the current
// 2-player game so it isn't immediately limiting if that grows.
pub const PLAYER_COLORS: [Color; 6] = [
    Color::srgb(0.85, 0.25, 0.25), // red
    Color::srgb(0.25, 0.55, 0.90), // blue
    Color::srgb(0.30, 0.75, 0.40), // green
    Color::srgb(0.90, 0.65, 0.15), // amber
    Color::srgb(0.60, 0.35, 0.85), // purple
    Color::srgb(0.90, 0.45, 0.65), // pink
];

/// The color of the player in this seat.
pub fn player_color(seat: usize) -> Color {
    PLAYER_COLORS[seat % PLAYER_COLORS.len()]
}

// The 8 classic Monopoly property group colors, in board order
// (brown, light blue, pink, orange, red, yellow, green, dark blue).
pub const PROPERTY_GROUP_COLORS: [Color; 8] = [
    Color::srgb(0.35, 0.20, 0.13),
    Color::srgb(0.53, 0.80, 0.92),
    Color::srgb(0.85, 0.30, 0.60),
    Color::srgb(0.90, 0.50, 0.15),
    Color::srgb(0.85, 0.15, 0.15),
    Color::srgb(0.95, 0.85, 0.20),
    Color::srgb(0.20, 0.60, 0.30),
    Color::srgb(0.10, 0.25, 0.55),
];

// Maps each of MAP1's 40 board positions to an index into
// `PROPERTY_GROUP_COLORS`, or `None` for non-property tiles.
// MAP1 (shared/src/maps/map1.rs) is the standard US board in standard
// order, so this is a fixed lookup rather than something derived at runtime.
const PROPERTY_GROUP_INDEX: [Option<usize>; 40] = [
    None,    // 0  Go
    Some(0), // 1  Mediterranean Avenue
    None,    // 2  Chance (Community Chest)
    Some(0), // 3  Baltic Avenue
    None,    // 4  Tax
    None,    // 5  Railroad
    Some(1), // 6  Oriental Avenue
    None,    // 7  Chance
    Some(1), // 8  Vermont Avenue
    Some(1), // 9  Connecticut Avenue
    None,    // 10 Jail
    Some(2), // 11 St. Charles Place
    None,    // 12 Utility
    Some(2), // 13 States Avenue
    Some(2), // 14 Virginia Avenue
    None,    // 15 Railroad
    Some(3), // 16 St. James Place
    None,    // 17 Chance (Community Chest)
    Some(3), // 18 Tennessee Avenue
    Some(3), // 19 New York Avenue
    None,    // 20 Free Parking
    Some(4), // 21 Kentucky Avenue
    None,    // 22 Chance (Community Chest)
    Some(4), // 23 Indiana Avenue
    Some(4), // 24 Illinois Avenue
    None,    // 25 Railroad
    Some(5), // 26 Atlantic Avenue
    Some(5), // 27 Ventnor Avenue
    None,    // 28 Utility
    Some(5), // 29 Marvin Gardens
    None,    // 30 Go To Jail
    Some(6), // 31 Pacific Avenue
    Some(6), // 32 North Carolina Avenue
    None,    // 33 Chance (Community Chest)
    Some(6), // 34 Pennsylvania Avenue
    None,    // 35 Railroad
    None,    // 36 Chance
    Some(7), // 37 Park Place
    None,    // 38 Luxury Tax
    Some(7), // 39 Boardwalk
];

pub fn property_group_color(board_index: usize) -> Option<Color> {
    PROPERTY_GROUP_INDEX
        .get(board_index)
        .copied()
        .flatten()
        .map(|i| PROPERTY_GROUP_COLORS[i])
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

// A standard clickable button shell, sized by the caller. Starts in the
// `BUTTON_NORMAL` state; interaction-driven color changes are handled by
// each screen's own button_system.
#[derive(Bundle)]
pub struct ButtonStyle {
    pub button: Button,
    pub node: Node,
    pub border_color: BorderColor,
    pub background: BackgroundColor,
}

pub fn button_bundle(width: f32, height: f32) -> ButtonStyle {
    ButtonStyle {
        button: Button,
        node: Node {
            width: Val::Px(width),
            height: Val::Px(height),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(RADIUS_SM)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        border_color: BorderColor::all(COLOR_PANEL_BORDER),
        background: BackgroundColor(BUTTON_NORMAL),
    }
}
