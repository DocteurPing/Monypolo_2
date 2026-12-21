use crate::board::{Deed, Group, Tile};
use lazy_static::lazy_static;

fn street(name: &str, group: Group, price: u32, house_cost: u32, rents: [u32; 6]) -> Tile {
    Tile::Property {
        name: name.to_owned(),
        group,
        deed: Deed::new(price),
        house_cost,
        rents,
        houses: 0,
    }
}

fn railroad(name: &str) -> Tile {
    Tile::Railroad {
        name: name.to_owned(),
        deed: Deed::new(200),
        rents: [25, 50, 100, 200],
    }
}

fn utility(name: &str) -> Tile {
    Tile::Utility {
        name: name.to_owned(),
        deed: Deed::new(150),
    }
}

lazy_static! {
    /// The standard board.
    pub static ref MAP1: Vec<Tile> = vec![
        Tile::Go { amount: 200 },
        street("Mediterranean Avenue", Group::Brown, 60, 50, [2, 10, 30, 90, 160, 250]),
        Tile::CommunityChest,
        street("Baltic Avenue", Group::Brown, 60, 50, [4, 20, 60, 180, 320, 450]),
        Tile::Tax { price: 200 },
        railroad("Reading Railroad"),
        street("Oriental Avenue", Group::LightBlue, 100, 50, [6, 30, 90, 270, 400, 550]),
        Tile::Chance,
        street("Vermont Avenue", Group::LightBlue, 100, 50, [6, 30, 90, 270, 400, 550]),
        street("Connecticut Avenue", Group::LightBlue, 120, 50, [8, 40, 100, 300, 450, 600]),
        Tile::Jail,
        street("St. Charles Place", Group::Pink, 140, 100, [10, 50, 150, 450, 625, 750]),
        utility("Electric Company"),
        street("States Avenue", Group::Pink, 140, 100, [10, 50, 150, 450, 625, 750]),
        street("Virginia Avenue", Group::Pink, 160, 100, [12, 60, 180, 500, 700, 900]),
        railroad("Pennsylvania Railroad"),
        street("St. James Place", Group::Orange, 180, 100, [14, 70, 200, 550, 750, 950]),
        Tile::CommunityChest,
        street("Tennessee Avenue", Group::Orange, 180, 100, [14, 70, 200, 550, 750, 950]),
        street("New York Avenue", Group::Orange, 200, 100, [16, 80, 220, 600, 800, 1000]),
        Tile::FreeParking,
        street("Kentucky Avenue", Group::Red, 220, 150, [18, 90, 250, 700, 875, 1050]),
        Tile::Chance,
        street("Indiana Avenue", Group::Red, 220, 150, [18, 90, 250, 700, 875, 1050]),
        street("Illinois Avenue", Group::Red, 240, 150, [20, 100, 300, 750, 925, 1100]),
        railroad("B&O Railroad"),
        street("Atlantic Avenue", Group::Yellow, 260, 150, [22, 110, 330, 800, 975, 1150]),
        street("Ventnor Avenue", Group::Yellow, 260, 150, [22, 110, 330, 800, 975, 1150]),
        utility("Water Works"),
        street("Marvin Gardens", Group::Yellow, 280, 150, [24, 120, 360, 850, 1025, 1200]),
        Tile::GoToJail,
        street("Pacific Avenue", Group::Green, 300, 200, [26, 130, 390, 900, 1100, 1275]),
        street("North Carolina Avenue", Group::Green, 300, 200, [26, 130, 390, 900, 1100, 1275]),
        Tile::CommunityChest,
        street("Pennsylvania Avenue", Group::Green, 320, 200, [28, 150, 450, 1000, 1200, 1400]),
        railroad("Short Line"),
        Tile::Chance,
        street("Park Place", Group::DarkBlue, 350, 200, [35, 175, 500, 1100, 1300, 1500]),
        Tile::LuxuryTax { price: 100 },
        street("Boardwalk", Group::DarkBlue, 400, 200, [50, 200, 600, 1400, 1700, 2000]),
    ];
}
