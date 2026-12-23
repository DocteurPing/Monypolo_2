use bevy::prelude::*;
use bevy::text::LetterSpacing;
use shared::board::Group;

// "Boardwalk after dark": the board's streets are Atlantic City's, so the look
// borrows from its Art Deco boardwalk at night. Sea-ink ground, brass for
// what can be done, cream like the paper of the title deeds.
pub const COLOR_BACKGROUND: Color = Color::srgb(0.043, 0.082, 0.094);
// The empty middle of the board, where the current turn is shown.
pub const COLOR_TABLE: Color = Color::srgb(0.067, 0.133, 0.145);
pub const COLOR_PANEL: Color = Color::srgb(0.078, 0.149, 0.161);
pub const COLOR_PANEL_BORDER: Color = Color::srgb(0.36, 0.31, 0.19);
pub const COLOR_TEXT_PRIMARY: Color = Color::srgb(0.95, 0.91, 0.84);
pub const COLOR_TEXT_SECONDARY: Color = Color::srgb(0.62, 0.70, 0.68);
pub const COLOR_ACCENT: Color = Color::srgb(0.89, 0.69, 0.29);
pub const COLOR_ACCENT_HOVER: Color = Color::srgb(0.96, 0.79, 0.43);
pub const COLOR_ACCENT_PRESSED: Color = Color::srgb(0.75, 0.56, 0.20);

// Semantic feedback colors
pub const COLOR_SUCCESS: Color = Color::srgb(0.42, 0.76, 0.49);
pub const COLOR_DANGER: Color = Color::srgb(0.72, 0.22, 0.18);
pub const COLOR_WARNING: Color = Color::srgb(0.92, 0.60, 0.24);
pub const COLOR_INFO: Color = Color::srgb(0.36, 0.56, 0.72);
// `COLOR_DANGER` is too dark to read as text on the background.
pub const COLOR_DANGER_TEXT: Color = Color::srgb(0.95, 0.52, 0.45);

// Board tile surfaces
pub const COLOR_TILE_DARK: Color = Color::srgb(0.16, 0.22, 0.23);
// Cards are drawn on these, so they look like the cards.
pub const COLOR_TILE_CHANCE: Color = Color::srgb(0.90, 0.85, 0.75);
pub const COLOR_TILE_UTILITY: Color = Color::srgb(0.22, 0.40, 0.42);
// Drawn at full tile size behind the (slightly inset) coloured face, so the
// leftover rim reads as a grout line separating neighbouring tiles.
pub const COLOR_TILE_GROUT: Color = Color::srgb(0.025, 0.05, 0.058);
pub const COLOR_HOUSE: Color = Color::srgb(0.42, 0.76, 0.49);
pub const COLOR_HOTEL: Color = Color::srgb(0.90, 0.33, 0.27);

// The tile card is a title deed, printed in dark ink on cream paper.
pub const COLOR_DEED: Color = Color::srgb(0.94, 0.90, 0.82);
pub const COLOR_DEED_EDGE: Color = Color::srgb(0.62, 0.55, 0.42);
pub const COLOR_DEED_INK: Color = INK_ON_LIGHT;
pub const COLOR_DEED_INK_SECONDARY: Color = Color::srgb(0.34, 0.30, 0.24);
// Brass that is dark enough to read on the deed.
pub const COLOR_DEED_ACCENT: Color = Color::srgb(0.50, 0.33, 0.05);

// The rays in the middle of the board, a little lighter than the table.
pub const COLOR_TABLE_RAY: Color = Color::srgb(0.078, 0.153, 0.165);
// Fine brass lines, like the ones that frame Art Deco signs.
pub const COLOR_DECO_LINE: Color = Color::srgba(0.89, 0.69, 0.29, 0.35);

pub const BUTTON_HOVERED: Color = Color::srgb(0.11, 0.20, 0.21);
pub const BUTTON_PRESSED: Color = Color::srgb(0.15, 0.26, 0.27);

const INK_ON_LIGHT: Color = Color::srgb(0.07, 0.06, 0.05);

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
    Color::srgb(0.88, 0.34, 0.29), // red
    Color::srgb(0.33, 0.58, 0.90), // blue
    Color::srgb(0.38, 0.75, 0.47), // green
    Color::srgb(0.94, 0.71, 0.26), // amber
    Color::srgb(0.62, 0.45, 0.88), // purple
    Color::srgb(0.92, 0.50, 0.69), // pink
];

/// The color of the player in this seat.
pub fn player_color(seat: usize) -> Color {
    PLAYER_COLORS[seat % PLAYER_COLORS.len()]
}

/// The classic color of a set.
pub fn group_color(group: Group) -> Color {
    match group {
        Group::Brown => Color::srgb(0.47, 0.29, 0.18),
        Group::LightBlue => Color::srgb(0.58, 0.79, 0.87),
        Group::Pink => Color::srgb(0.84, 0.40, 0.58),
        Group::Orange => Color::srgb(0.91, 0.55, 0.24),
        Group::Red => Color::srgb(0.72, 0.18, 0.17),
        Group::Yellow => Color::srgb(0.93, 0.80, 0.33),
        Group::Green => Color::srgb(0.16, 0.44, 0.30),
        Group::DarkBlue => Color::srgb(0.17, 0.29, 0.58),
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

/// Headlines stand out by their weight as well as their size.
pub fn heading_font(size: f32) -> TextFont {
    TextFont {
        weight: FontWeight::SEMIBOLD,
        ..TextFont::from_font_size(size)
    }
}

/// For what can be clicked, and the numbers that matter.
pub fn strong_font(size: f32) -> TextFont {
    TextFont {
        weight: FontWeight::MEDIUM,
        ..TextFont::from_font_size(size)
    }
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
    /// A second, finer line around the border, as on Art Deco signs.
    pub outline: Outline,
}

pub fn panel_style() -> PanelStyle {
    PanelStyle {
        background: BackgroundColor(COLOR_PANEL),
        border_color: BorderColor::all(COLOR_PANEL_BORDER),
        outline: deco_outline(),
    }
}

/// The top right corner of the screen, for buttons next to each other.
pub fn corner() -> Node {
    Node {
        position_type: PositionType::Absolute,
        top: Val::Px(SPACING_MD),
        right: Val::Px(SPACING_MD),
        column_gap: Val::Px(SPACING_SM),
        ..default()
    }
}

pub fn deco_outline() -> Outline {
    Outline::new(Val::Px(1.0), Val::Px(3.0), COLOR_DECO_LINE)
}

/// The name of the game, spaced out like the letters of a hotel sign, over a
/// rule with a diamond like the board.
pub fn spawn_wordmark(parent: &mut ChildSpawnerCommands, size: f32) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(size * 0.2),
            ..default()
        })
        .with_children(|wordmark| {
            wordmark.spawn((
                Text::new("MONYPOLO"),
                heading_font(size),
                TextColor(COLOR_ACCENT),
                LetterSpacing::Rem(0.22),
                // The spacing after the last letter would push it off center.
                Node {
                    margin: UiRect::left(Val::Px(size * 0.22)),
                    ..default()
                },
            ));
            wordmark
                .spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(size * 0.15),
                    ..default()
                })
                .with_children(|rule| {
                    let line = || {
                        (
                            Node {
                                width: Val::Px(size * 1.8),
                                height: Val::Px(1.0),
                                ..default()
                            },
                            BackgroundColor(COLOR_ACCENT.with_alpha(0.6)),
                        )
                    };
                    let side = (size * 0.16).round();
                    rule.spawn(line());
                    rule.spawn((
                        Node {
                            width: Val::Px(side),
                            height: Val::Px(side),
                            ..default()
                        },
                        UiTransform::from_rotation(Rot2::degrees(45.0)),
                        BackgroundColor(COLOR_ACCENT),
                    ));
                    rule.spawn(line());
                });
        });
}

#[cfg(test)]
mod tests;
