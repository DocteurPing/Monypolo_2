//! What owners can do with their tiles, and what those bring in.
//!
//! The server uses this to enforce the rules, and the client to show what is
//! possible.

use crate::board::{Group, Tile, HOTEL};
use crate::protocol::Rejection;
use uuid::Uuid;

/// What a player pays for landing on a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rent {
    Fixed(u32),
    /// This many times what the dice show.
    TimesDice(u32),
}

impl Rent {
    pub fn amount(self, dice_total: u8) -> u32 {
        match self {
            Rent::Fixed(amount) => amount,
            Rent::TimesDice(times) => times * u32::from(dice_total),
        }
    }
}

/// The tiles of a set.
pub fn group_tiles(board: &[Tile], group: Group) -> impl Iterator<Item = &Tile> {
    board.iter().filter(move |tile| tile.group() == Some(group))
}

/// Whether a player owns every tile of a set.
pub fn owns_group(board: &[Tile], group: Group, player: Uuid) -> bool {
    group_tiles(board, group).all(|tile| tile.owner() == Some(player))
}

fn group_has_houses(board: &[Tile], tile: &Tile) -> bool {
    tile.group()
        .is_some_and(|group| group_tiles(board, group).any(|tile| tile.houses() > 0))
}

/// The rent for a tile, or `None` if nobody has to pay there.
pub fn rent(board: &[Tile], position: usize) -> Option<Rent> {
    let tile = board.get(position)?;
    let owner = tile.owner()?;
    if tile.is_mortgaged() {
        return None;
    }
    let owned_like = |is_kind: fn(&Tile) -> bool| {
        let is_counted = |tile: &&Tile| is_kind(tile) && tile.owner() == Some(owner);
        board.iter().filter(is_counted).count()
    };
    Some(match tile {
        Tile::Property {
            rents,
            houses,
            group,
            ..
        } => {
            let rent = rents[usize::from((*houses).min(HOTEL))];
            // A full set is worth more even before there are houses on it.
            let is_doubled = *houses == 0 && owns_group(board, *group, owner);
            Rent::Fixed(if is_doubled { 2 * rent } else { rent })
        }
        Tile::Railroad { rents, .. } => {
            let owned = owned_like(|tile| matches!(tile, Tile::Railroad { .. }));
            Rent::Fixed(rents[owned.clamp(1, rents.len()) - 1])
        }
        Tile::Utility { .. } => {
            let owned = owned_like(|tile| matches!(tile, Tile::Utility { .. }));
            Rent::TimesDice(if owned > 1 { 10 } else { 4 })
        }
        _ => return None,
    })
}

fn owned_tile(board: &[Tile], position: usize, player: Uuid) -> Result<&Tile, Rejection> {
    board
        .get(position)
        .filter(|tile| tile.owner() == Some(player))
        .ok_or(Rejection::NotYours)
}

/// What the next house costs here, if the player can build it.
pub fn build_cost(board: &[Tile], position: usize, player: Uuid) -> Result<u32, Rejection> {
    let tile = owned_tile(board, position, player)?;
    let Tile::Property {
        group,
        house_cost,
        houses,
        ..
    } = tile
    else {
        return Err(Rejection::CannotBuildHere);
    };
    if !owns_group(board, *group, player) {
        return Err(Rejection::NeedsFullSet);
    }
    if group_tiles(board, *group).any(Tile::is_mortgaged) {
        return Err(Rejection::IsMortgaged);
    }
    if *houses >= HOTEL {
        return Err(Rejection::CannotBuildHere);
    }
    if group_tiles(board, *group).any(|tile| tile.houses() < *houses) {
        return Err(Rejection::BuildEvenly);
    }
    Ok(*house_cost)
}

/// What the bank pays for the last house here, if the player can sell it.
pub fn house_value(board: &[Tile], position: usize, player: Uuid) -> Result<u32, Rejection> {
    match owned_tile(board, position, player)? {
        Tile::Property { houses: 0, .. } => Err(Rejection::NoHouses),
        Tile::Property {
            group,
            house_cost,
            houses,
            ..
        } => {
            if group_tiles(board, *group).any(|tile| tile.houses() > *houses) {
                return Err(Rejection::BuildEvenly);
            }
            Ok(house_cost / 2)
        }
        _ => Err(Rejection::NoHouses),
    }
}

/// What the bank lends for this tile, if the player can mortgage it.
pub fn mortgage_value(board: &[Tile], position: usize, player: Uuid) -> Result<u32, Rejection> {
    let tile = owned_tile(board, position, player)?;
    let deed = tile.deed().ok_or(Rejection::NotYours)?;
    if deed.is_mortgaged {
        return Err(Rejection::IsMortgaged);
    }
    if group_has_houses(board, tile) {
        return Err(Rejection::HasHouses);
    }
    Ok(deed.mortgage_value())
}

/// What it costs to pay back the mortgage on this tile.
pub fn lift_cost(board: &[Tile], position: usize, player: Uuid) -> Result<u32, Rejection> {
    let deed = owned_tile(board, position, player)?.deed();
    deed.filter(|deed| deed.is_mortgaged)
        .map(|deed| deed.lift_cost())
        .ok_or(Rejection::NotMortgaged)
}

/// Whether a player can give this tile to someone else.
pub fn check_tradable(board: &[Tile], position: usize, player: Uuid) -> Result<(), Rejection> {
    let tile = owned_tile(board, position, player)?;
    if group_has_houses(board, tile) {
        return Err(Rejection::HasHouses);
    }
    Ok(())
}

/// What a player gets for selling every house and mortgaging every tile.
pub fn raisable(board: &[Tile], player: Uuid) -> u32 {
    board
        .iter()
        .filter(|tile| tile.owner() == Some(player))
        .map(|tile| {
            let houses = match tile {
                Tile::Property {
                    house_cost, houses, ..
                } => house_cost / 2 * u32::from(*houses),
                _ => 0,
            };
            let deed = tile.deed().filter(|deed| !deed.is_mortgaged);
            houses + deed.map_or(0, |deed| deed.mortgage_value())
        })
        .sum()
}

#[cfg(test)]
mod tests;
