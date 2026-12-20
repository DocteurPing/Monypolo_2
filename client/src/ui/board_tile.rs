use crate::game_state::GamesState;
use crate::screens::board::{TILE_HEIGHT, TILE_WIDTH};
use crate::ui::theme;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::sprite_render::{ColorMaterial, MeshMaterial2d};
use shared::board::Tile;

// How much the coloured face is inset inside its full-size footprint. The
// gap left over reads as a grout line between neighbouring tiles.
const TILE_INSET: f32 = 0.88;
const LABEL_FONT_SIZE: f32 = 11.0;
const PRICE_FONT_SIZE: f32 = 10.0;
// Labels that don't fit in this width are made smaller.
const LABEL_WIDTH: f32 = 74.0;
// Names with more characters are shortened.
const LONGEST_NAME: usize = 10;
// The width of a character, relative to the font size.
const CHARACTER_WIDTH: f32 = 0.6;
// Texts are drawn this much larger and scaled back down, so that they stay
// sharp when a large window magnifies the board.
const TEXT_SUPERSAMPLING: f32 = 3.0;

/// Builds an isometric diamond (rhombus) `width` across and `height` tall,
/// centred on its origin.
///
/// This is what makes the board actually read as isometric: the tile
/// *positions* were always projected isometrically, but drawing axis-aligned
/// rectangles at those positions just looks like a skewed grid of overlapping
/// boxes. A diamond of exactly `TILE_WIDTH` x `TILE_HEIGHT` tessellates
/// seamlessly at the offsets `generate_positions` produces.
pub(crate) fn diamond_mesh(width: f32, height: f32) -> Mesh {
    let hw = width / 2.0;
    let hh = height / 2.0;
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [0.0, hh, 0.0],  // top
            [hw, 0.0, 0.0],  // right
            [0.0, -hh, 0.0], // bottom
            [-hw, 0.0, 0.0], // left
        ],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4])
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]],
    )
    // Counter-clockwise winding, so the faces are front-facing and survive culling.
    .with_inserted_indices(Indices::U32(vec![0, 3, 2, 0, 2, 1]))
}

/// Shared meshes for the board, built once at startup.
pub(crate) struct TileMeshes {
    pub(crate) outer: Handle<Mesh>,
    pub(crate) face: Handle<Mesh>,
}

impl TileMeshes {
    pub(crate) fn new(meshes: &mut Assets<Mesh>) -> Self {
        TileMeshes {
            outer: meshes.add(diamond_mesh(TILE_WIDTH, TILE_HEIGHT)),
            face: meshes.add(diamond_mesh(
                TILE_WIDTH * TILE_INSET,
                TILE_HEIGHT * TILE_INSET,
            )),
        }
    }
}

/// A tile on screen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TileEntity {
    pub(crate) root: Entity,
    /// Tiles that can't be bought have none.
    pub(crate) price: Option<Entity>,
}

/// Takes the place of the grout line around a tile that stands out.
#[derive(Component)]
pub(crate) struct TileHighlight(usize);

pub(crate) fn highlight_system(
    state: Res<GamesState>,
    mut highlights: Query<(&TileHighlight, &mut Visibility)>,
) {
    for (TileHighlight(position), mut visibility) in &mut highlights {
        visibility.set_if_neq(if state.is_highlighted(*position) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// A house seen from the front, `size` wide and high, with its center on the
/// origin.
pub(crate) fn house_mesh(size: f32) -> Mesh {
    let half = size / 2.0;
    let wall = half * 0.75;
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-wall, -half, 0.0],
            [wall, -half, 0.0],
            [wall, 0.0, 0.0],
            [-wall, 0.0, 0.0],
            // The roof
            [half, 0.0, 0.0],
            [0.0, half, 0.0],
            [-half, 0.0, 0.0],
        ],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 7])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 7])
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3, 6, 4, 5]))
}

/// The full name of a tile.
pub(crate) fn tile_name(tile: &Tile) -> &str {
    match tile {
        Tile::Property { name, .. } => name,
        Tile::Chance => "Chance",
        Tile::CommunityChest => "Community Chest",
        Tile::Railroad { .. } => "Railroad",
        Tile::Utility { .. } => "Utility",
        Tile::Tax { .. } => "Tax",
        Tile::LuxuryTax { .. } => "Luxury Tax",
        Tile::Go { .. } => "GO",
        Tile::Jail => "Jail",
        Tile::GoToJail => "Go to Jail",
        Tile::FreeParking => "Free Parking",
    }
}

/// A name that is short enough to write on a tile.
pub(crate) fn short_name(tile: &Tile) -> String {
    let name = tile_name(tile);
    if name.len() <= LONGEST_NAME {
        return name.to_owned();
    }
    let name = [" Avenue", " Place", " Gardens"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    name.replace("North ", "N. ").replace("Community ", "")
}

/// Properties have the color of their group, which makes sets recognisable at
/// a glance.
pub(crate) fn tile_color(tile: &Tile) -> Color {
    match tile {
        Tile::Go { .. } => theme::COLOR_SUCCESS,
        Tile::Jail => theme::COLOR_INFO,
        Tile::GoToJail => theme::COLOR_DANGER,
        Tile::FreeParking | Tile::Tax { .. } | Tile::LuxuryTax { .. } => theme::COLOR_WARNING,
        Tile::Chance | Tile::CommunityChest => theme::COLOR_TILE_CHANCE,
        Tile::Railroad { .. } => theme::COLOR_TILE_DARK,
        Tile::Utility { .. } => theme::COLOR_TILE_UTILITY,
        Tile::Property { group, .. } => theme::group_color(*group),
    }
}

/// The letter that stands for a player on tokens and owned tiles.
pub(crate) fn initial(name: &str) -> String {
    let first = name.chars().next();
    first.map_or_else(String::new, |c| c.to_uppercase().to_string())
}

/// A text on the board.
pub(crate) fn board_text(text: String, size: f32, color: Color, position: Vec3) -> impl Bundle {
    (
        Text2d::new(text),
        TextFont::from_font_size(size * TEXT_SUPERSAMPLING),
        TextColor(color),
        Transform::from_translation(position).with_scale(Vec3::splat(1.0 / TEXT_SUPERSAMPLING)),
    )
}

/// Spawns one isometric board tile: a dark full-size diamond acting as the
/// grout line, with the coloured face and its labels as children. Scaling the
/// root (the landing pulse) affects the whole tile.
pub(crate) fn spawn_tile(
    commands: &mut Commands,
    tile_meshes: &TileMeshes,
    materials: &mut Assets<ColorMaterial>,
    index: usize,
    tile: &Tile,
    translation: Vec3,
    board: Entity,
) -> TileEntity {
    let color = tile_color(tile);
    let ink = theme::ink_for(color);
    let root = commands
        .spawn((
            Mesh2d(tile_meshes.outer.clone()),
            MeshMaterial2d(materials.add(theme::COLOR_TILE_GROUT)),
            Transform::from_translation(translation),
            Name::new(format!("Tile_{index}")),
            ChildOf(board),
        ))
        .id();
    commands.spawn((
        Mesh2d(tile_meshes.outer.clone()),
        MeshMaterial2d(materials.add(theme::COLOR_ACCENT_HOVER)),
        Transform::from_xyz(0.0, 0.0, 0.05),
        Visibility::Hidden,
        TileHighlight(index),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh2d(tile_meshes.face.clone()),
        MeshMaterial2d(materials.add(color)),
        Transform::from_xyz(0.0, 0.0, 0.1),
        ChildOf(root),
    ));

    // What can be paid for, or has to be paid.
    let price = match tile {
        Tile::Tax { price } | Tile::LuxuryTax { price } => Some(*price),
        tile => tile.price(),
    };
    let label = short_name(tile);
    let fitting_size = LABEL_WIDTH / (label.chars().count() as f32 * CHARACTER_WIDTH);
    let label_y = if price.is_some() { 3.0 } else { 0.0 };
    commands.spawn((
        board_text(
            label,
            fitting_size.min(LABEL_FONT_SIZE),
            ink,
            Vec3::new(0.0, label_y, 0.2),
        ),
        ChildOf(root),
    ));
    let price = price.map(|price| {
        let position = Vec3::new(0.0, -10.0, 0.2);
        commands
            .spawn((
                board_text(format!("${price}"), PRICE_FONT_SIZE, ink, position),
                ChildOf(root),
            ))
            .id()
    });
    TileEntity { root, price }
}

#[cfg(test)]
mod tests;
