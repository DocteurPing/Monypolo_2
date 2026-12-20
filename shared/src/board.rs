use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PropertyLevel {
    None = 0,
    House1 = 1,
    House2 = 2,
    House3 = 3,
    House4 = 4,
    Hotel = 5,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tile {
    Property {
        name: String,
        costs: Vec<u32>,
        rents: Vec<u32>,
        level: PropertyLevel,
        owner: Option<Uuid>,
    },
    Chance(String),
    Jail,
    GoToJail,
    Go {
        amount: u32,
    },
    FreeParking,
    Railroad {
        owner: Option<Uuid>,
        cost: u32,
        rents: Vec<u32>,
    },
    Utility {
        cost: u32,
        owner: Option<Uuid>,
    },
    Tax {
        price: u32,
    },
    LuxuryTax {
        price: u32,
    },
}

impl Tile {
    /// What it costs to buy this tile, or `None` if it can't be bought.
    pub fn price(&self) -> Option<u32> {
        match self {
            Tile::Property { costs, .. } => costs.first().copied(),
            Tile::Railroad { cost, .. } | Tile::Utility { cost, .. } => Some(*cost),
            _ => None,
        }
    }

    /// Who owns this tile, or `None` if it is unowned or can't be owned.
    pub fn owner(&self) -> Option<Uuid> {
        match self {
            Tile::Property { owner, .. }
            | Tile::Railroad { owner, .. }
            | Tile::Utility { owner, .. } => *owner,
            _ => None,
        }
    }

    /// Changes the owner. Does nothing on tiles that can't be owned.
    pub fn set_owner(&mut self, new_owner: Option<Uuid>) {
        if let Tile::Property { owner, .. }
        | Tile::Railroad { owner, .. }
        | Tile::Utility { owner, .. } = self
        {
            *owner = new_owner;
        }
    }
}
