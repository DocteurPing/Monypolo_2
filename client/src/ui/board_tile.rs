use crate::game_state::GamesState;
use crate::screens::board::{TILE_HEIGHT, TILE_WIDTH};
use crate::ui::{fonts, theme};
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
// Smaller labels would be hard to read.
const SMALLEST_LABEL_SIZE: f32 = 9.0;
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
/// Every other ray of a sunburst that fills a diamond, starting at its right
/// corner.
pub(crate) fn sunburst_mesh(width: f32, height: f32, rays: u32) -> Mesh {
    let (hw, hh) = (width / 2.0, height / 2.0);
    // Where a ray in this direction leaves the diamond.
    let edge = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        let distance = 1.0 / (cos.abs() / hw + sin.abs() / hh);
        [cos * distance, sin * distance, 0.0]
    };
    let step = std::f32::consts::TAU / rays as f32;
    let mut positions = vec![[0.0, 0.0, 0.0]];
    for ray in (0..rays).step_by(2) {
        positions.push(edge(ray as f32 * step));
        positions.push(edge((ray + 1) as f32 * step));
    }
    let count = positions.len();
    let indices = (1..count as u32).step_by(2).flat_map(|i| [0, i, i + 1]);
    flat_mesh(positions, indices.collect())
}

/// The outline of a diamond, as a line this thick.
pub(crate) fn diamond_ring_mesh(width: f32, height: f32, thickness: f32) -> Mesh {
    let (hw, hh) = (width / 2.0, height / 2.0);
    // Moving the corners in by this much keeps the edges equally thick.
    let slope = (hw * hw + hh * hh).sqrt();
    let (iw, ih) = (hw - thickness * slope / hh, hh - thickness * slope / hw);
    let positions = vec![
        [0.0, hh, 0.0],
        [hw, 0.0, 0.0],
        [0.0, -hh, 0.0],
        [-hw, 0.0, 0.0],
        [0.0, ih, 0.0],
        [iw, 0.0, 0.0],
        [0.0, -ih, 0.0],
        [-iw, 0.0, 0.0],
    ];
    let indices = (0..4u32).flat_map(|corner| {
        let next = (corner + 1) % 4;
        // Clockwise around the diamond, so counter-clockwise here.
        [corner, corner + 4, next, next, corner + 4, next + 4]
    });
    flat_mesh(positions, indices.collect())
}

fn flat_mesh(positions: Vec<[f32; 3]>, mut indices: Vec<u32>) -> Mesh {
    // Faces have to wind counter-clockwise to be seen.
    for triangle in indices.chunks_mut(3) {
        let [a, b, c] = [0, 1, 2].map(|i| positions[triangle[i] as usize]);
        let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if cross < 0.0 {
            triangle.swap(1, 2);
        }
    }
    let count = positions.len();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; count])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; count])
    .with_inserted_indices(Indices::U32(indices))
}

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

/// Darkens a tile, with everything on it.
#[derive(Component)]
pub(crate) struct TileDim(usize);

/// How dark a tile gets when it has no part in a trade.
const DIM: f32 = 0.6;

fn shown_if(is_shown: bool) -> Visibility {
    if is_shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

pub(crate) fn highlight_system(
    state: Res<GamesState>,
    mut highlights: Query<(&TileHighlight, &mut Visibility), Without<TileDim>>,
    mut dims: Query<(&TileDim, &mut Visibility), Without<TileHighlight>>,
) {
    for (TileHighlight(position), mut visibility) in &mut highlights {
        visibility.set_if_neq(shown_if(state.is_highlighted(*position)));
    }
    for (TileDim(position), mut visibility) in &mut dims {
        visibility.set_if_neq(shown_if(state.is_out_of_trade(*position)));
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
        Tile::Property { name, .. } | Tile::Railroad { name, .. } | Tile::Utility { name, .. } => {
            name
        }
        Tile::Chance => "Chance",
        Tile::CommunityChest => "Community Chest",
        Tile::Tax { .. } => "Income Tax",
        Tile::LuxuryTax { .. } => "Luxury Tax",
        Tile::Go { .. } => "GO",
        Tile::Jail => "Jail",
        Tile::GoToJail => "Go to Jail",
        Tile::FreeParking => "Free Parking",
    }
}

/// The colored part of a tile, inside the grout.
pub(crate) fn face_size() -> Vec2 {
    Vec2::new(TILE_WIDTH, TILE_HEIGHT) * TILE_INSET
}

/// Whether the name can be written on a tile at this size.
fn fits_on_tile(name: &str, size: f32) -> bool {
    fonts::em_width(name) * size <= LABEL_WIDTH
}

/// A name that is short enough to write on a tile.
pub(crate) fn short_name(tile: &Tile) -> String {
    let name = tile_name(tile);
    if fits_on_tile(name, LABEL_FONT_SIZE) {
        return name.to_owned();
    }
    let name = [" Avenue", " Place", " Gardens"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    let name = (name.replace("North ", "N. ").replace("Community ", ""))
        .replace(" Railroad", " RR")
        .replace(" Company", " Co.");
    if fits_on_tile(&name, SMALLEST_LABEL_SIZE) {
        name
    } else {
        name.replace("Pennsylvania ", "Penn. ")
    }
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
        // Small text on colors needs some weight.
        theme::strong_font(size * TEXT_SUPERSAMPLING),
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
    // Above the owner's marker and the houses.
    commands.spawn((
        Mesh2d(tile_meshes.outer.clone()),
        MeshMaterial2d(materials.add(theme::COLOR_TILE_GROUT.with_alpha(DIM))),
        Transform::from_xyz(0.0, 0.0, 0.8),
        Visibility::Hidden,
        TileDim(index),
        ChildOf(root),
    ));

    // What can be paid for, or has to be paid.
    let price = match tile {
        Tile::Tax { price } | Tile::LuxuryTax { price } => Some(*price),
        tile => tile.price(),
    };
    let label = short_name(tile);
    let fitting_size = LABEL_WIDTH / fonts::em_width(&label);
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
