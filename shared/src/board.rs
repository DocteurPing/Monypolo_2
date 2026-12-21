use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// With this many houses, a property has a hotel instead.
pub const HOTEL: u8 = 5;

/// The sets that properties belong to, in board order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Group {
    Brown,
    LightBlue,
    Pink,
    Orange,
    Red,
    Yellow,
    Green,
    DarkBlue,
}

/// What everything that can be owned has in common.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deed {
    pub price: u32,
    pub owner: Option<Uuid>,
    pub is_mortgaged: bool,
}

impl Deed {
    pub fn new(price: u32) -> Self {
        Self {
            price,
            owner: None,
            is_mortgaged: false,
        }
    }

    /// What the bank lends for it.
    pub fn mortgage_value(&self) -> u32 {
        self.price / 2
    }

    /// What it costs to pay the mortgage back, with 10% interest.
    pub fn lift_cost(&self) -> u32 {
        self.mortgage_value() + self.mortgage_value().div_ceil(10)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tile {
    Property {
        name: String,
        group: Group,
        deed: Deed,
        /// What each house costs, and the hotel after the fourth one.
        house_cost: u32,
        /// By number of houses. The last one is for a hotel.
        rents: [u32; 6],
        /// Up to [`HOTEL`].
        houses: u8,
    },
    Railroad {
        name: String,
        deed: Deed,
        /// By how many railroads the owner has, starting with one.
        rents: [u32; 4],
    },
    Utility {
        name: String,
        deed: Deed,
    },
    Chance,
    CommunityChest,
    Jail,
    GoToJail,
    Go {
        amount: u32,
    },
    FreeParking,
    Tax {
        price: u32,
    },
    LuxuryTax {
        price: u32,
    },
}

impl Tile {
    /// `None` if this tile can't be owned.
    pub fn deed(&self) -> Option<&Deed> {
        match self {
            Tile::Property { deed, .. }
            | Tile::Railroad { deed, .. }
            | Tile::Utility { deed, .. } => Some(deed),
            _ => None,
        }
    }

    pub fn deed_mut(&mut self) -> Option<&mut Deed> {
        match self {
            Tile::Property { deed, .. }
            | Tile::Railroad { deed, .. }
            | Tile::Utility { deed, .. } => Some(deed),
            _ => None,
        }
    }

    /// What it costs to buy this tile, or `None` if it can't be bought.
    pub fn price(&self) -> Option<u32> {
        self.deed().map(|deed| deed.price)
    }

    /// Who owns this tile, or `None` if it is unowned or can't be owned.
    pub fn owner(&self) -> Option<Uuid> {
        self.deed()?.owner
    }

    /// Changes the owner. Does nothing on tiles that can't be owned.
    pub fn set_owner(&mut self, owner: Option<Uuid>) {
        if let Some(deed) = self.deed_mut() {
            deed.owner = owner;
        }
    }

    pub fn is_mortgaged(&self) -> bool {
        self.deed().is_some_and(|deed| deed.is_mortgaged)
    }

    /// The set this tile belongs to, if it can have houses.
    pub fn group(&self) -> Option<Group> {
        match self {
            Tile::Property { group, .. } => Some(*group),
            _ => None,
        }
    }

    pub fn houses(&self) -> u8 {
        match self {
            Tile::Property { houses, .. } => *houses,
            _ => 0,
        }
    }

    /// Changes the number of houses. Does nothing on tiles that can't have any.
    pub fn set_houses(&mut self, count: u8) {
        if let Tile::Property { houses, .. } = self {
            *houses = count;
        }
    }
}
