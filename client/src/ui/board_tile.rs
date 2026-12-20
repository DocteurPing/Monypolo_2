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
const LABEL_FONT_SIZE: f32 = 9.0;
const PRICE_FONT_SIZE: f32 = 8.0;
const INK_ON_LIGHT: Color = Color::srgb(0.11, 0.11, 0.13);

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

struct TileVisual {
    face_color: Color,
    label: String,
    price: Option<u32>,
}

fn short_name(name: &str) -> String {
    name.split_whitespace().next().unwrap_or(name).to_owned()
}

/// Picks dark or light text depending on how bright the tile is, so labels
/// stay readable on both the pale yellow and the dark blue property groups.
fn ink_for(background: Color) -> Color {
    let c = background.to_srgba();
    let luminance = 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue;
    if luminance > 0.55 {
        INK_ON_LIGHT
    } else {
        theme::COLOR_TEXT_PRIMARY
    }
}

fn tile_visual(index: usize, tile: &Tile) -> TileVisual {
    match tile {
        Tile::Go { .. } => TileVisual {
            face_color: theme::COLOR_SUCCESS,
            label: "GO".to_owned(),
            price: None,
        },
        Tile::Jail => TileVisual {
            face_color: theme::COLOR_INFO,
            label: "JAIL".to_owned(),
            price: None,
        },
        Tile::GoToJail => TileVisual {
            face_color: theme::COLOR_DANGER,
            label: "GO TO JAIL".to_owned(),
            price: None,
        },
        Tile::FreeParking => TileVisual {
            face_color: theme::COLOR_WARNING,
            label: "FREE".to_owned(),
            price: None,
        },
        Tile::Chance(_) => TileVisual {
            face_color: Color::srgb(0.55, 0.35, 0.75),
            label: "?".to_owned(),
            price: None,
        },
        Tile::Tax { price } | Tile::LuxuryTax { price } => TileVisual {
            face_color: theme::COLOR_WARNING,
            label: "TAX".to_owned(),
            price: Some(*price),
        },
        Tile::Railroad { cost, .. } => TileVisual {
            face_color: theme::COLOR_TILE_DARK,
            label: "RAIL".to_owned(),
            price: Some(*cost),
        },
        Tile::Utility { cost, .. } => TileVisual {
            face_color: Color::srgb(0.25, 0.55, 0.55),
            label: "UTIL".to_owned(),
            price: Some(*cost),
        },
        // Properties are drawn in their Monopoly colour group, which makes
        // sets recognisable at a glance without needing a separate band.
        Tile::Property { name, costs, .. } => TileVisual {
            face_color: theme::property_group_color(index).unwrap_or(theme::COLOR_TILE_NEUTRAL),
            label: short_name(name),
            price: Some(costs[0]),
        },
    }
}

/// Spawns one isometric board tile: a dark full-size diamond acting as the
/// grout line, with the coloured face and its labels as children. Returns the
/// outer entity, so scaling it (the landing pulse) or adding an ownership
/// marker affects the whole tile.
pub(crate) fn spawn_tile(
    commands: &mut Commands,
    tile_meshes: &TileMeshes,
    materials: &mut Assets<ColorMaterial>,
    index: usize,
    tile: &Tile,
    translation: Vec3,
) -> Entity {
    let visual = tile_visual(index, tile);
    let ink = ink_for(visual.face_color);

    commands
        .spawn((
            Mesh2d(tile_meshes.outer.clone()),
            MeshMaterial2d(materials.add(theme::COLOR_TILE_GROUT)),
            Transform::from_translation(translation),
            Name::new(format!("Tile_{index}")),
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh2d(tile_meshes.face.clone()),
                MeshMaterial2d(materials.add(visual.face_color)),
                Transform::from_xyz(0.0, 0.0, 0.1),
            ));

            let label_y = if visual.price.is_some() {
                TILE_HEIGHT / 9.0
            } else {
                0.0
            };
            parent.spawn((
                Text2d::new(visual.label),
                TextFont::from_font_size(LABEL_FONT_SIZE),
                TextColor(ink),
                Transform::from_xyz(0.0, label_y, 0.2),
            ));

            if let Some(price) = visual.price {
                parent.spawn((
                    Text2d::new(format!("${price}")),
                    TextFont::from_font_size(PRICE_FONT_SIZE),
                    TextColor(ink),
                    Transform::from_xyz(0.0, -TILE_HEIGHT / 6.0, 0.2),
                ));
            }
        })
        .id()
}
