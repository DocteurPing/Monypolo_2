//! What happened in the game, in words.

use crate::game_state::player_name;
use crate::ui::board_tile::tile_name;
use crate::ui::toast::ToastKind;
use shared::board::HOTEL;
use shared::protocol::{
    GameEvent, GameSnapshot, Rejection, Trade, TradeItems, MAX_NAME_LENGTH, MIN_RAISE,
    PLAYERS_PER_GAME, TRADES_PER_TURN,
};
use uuid::Uuid;

/// A trade with more tiles than this only names some of them, as the log doesn't
/// have room for all.
const MOST_TILES: usize = 4;

/// The line in the log for an event, or `None` if the screen already shows it.
pub(crate) fn describe_event(
    event: &GameEvent,
    game: &GameSnapshot,
) -> Option<(String, ToastKind)> {
    let name = |player: &Uuid| player_name(game, *player);
    let tile = |position: &usize| game.board.get(*position).map_or("this tile", tile_name);
    Some(match event {
        GameEvent::TurnStarted { .. }
        | GameEvent::Moved { .. }
        | GameEvent::BuyOffered { .. }
        | GameEvent::PaymentDue { .. }
        | GameEvent::AuctionStarted { .. }
        | GameEvent::GameOver { .. } => return None,
        // The card said so.
        GameEvent::PrizeReceived { .. } | GameEvent::GiftPaid { .. } => return None,
        GameEvent::TurnTimedOut { player } => (
            format!("{} took too long", name(player)),
            ToastKind::Warning,
        ),
        GameEvent::DiceRolled {
            player,
            dice: (dice1, dice2),
        } if dice1 == dice2 => (
            format!("{} rolled two {dice1}s", name(player)),
            ToastKind::Info,
        ),
        GameEvent::DiceRolled {
            player,
            dice: (dice1, dice2),
        } => (
            format!("{} rolled {dice1} and {dice2}", name(player)),
            ToastKind::Info,
        ),
        GameEvent::GoMoneyReceived { player, amount } => (
            format!("{} got ${amount} from GO!", name(player)),
            ToastKind::Success,
        ),
        GameEvent::PropertyBought { player, position } => (
            format!("{} bought {}!", name(player), tile(position)),
            ToastKind::Success,
        ),
        GameEvent::BuyDeclined { player, position } => (
            format!("{} did not buy {}", name(player), tile(position)),
            ToastKind::Info,
        ),
        GameEvent::BidPlaced { player, amount } => {
            (format!("{} bid ${amount}", name(player)), ToastKind::Info)
        }
        GameEvent::AuctionPassed { player } => {
            (format!("{} passed", name(player)), ToastKind::Info)
        }
        GameEvent::AuctionWon {
            player,
            position,
            amount,
        } => (
            format!("{} won {} for ${amount}!", name(player), tile(position)),
            ToastKind::Success,
        ),
        GameEvent::AuctionFailed { position } => {
            (format!("Nobody wanted {}", tile(position)), ToastKind::Info)
        }
        GameEvent::HouseBuilt {
            player,
            position,
            houses,
            ..
        } => {
            let building = if *houses == HOTEL { "hotel" } else { "house" };
            (
                format!("{} built a {building} on {}", name(player), tile(position)),
                ToastKind::Success,
            )
        }
        GameEvent::HousesSold {
            player,
            position,
            houses,
            amount,
        } => {
            let building = if houses + 1 == HOTEL {
                "hotel"
            } else {
                "house"
            };
            (
                format!(
                    "{} sold a {building} on {} for ${amount}",
                    name(player),
                    tile(position)
                ),
                ToastKind::Info,
            )
        }
        GameEvent::TileMortgaged {
            player,
            position,
            amount,
        } => (
            format!(
                "{} mortgaged {} for ${amount}",
                name(player),
                tile(position)
            ),
            ToastKind::Info,
        ),
        GameEvent::MortgageLifted {
            player, position, ..
        } => (
            format!(
                "{} paid back the mortgage on {}",
                name(player),
                tile(position)
            ),
            ToastKind::Info,
        ),
        GameEvent::TradeOffered { trade } => {
            (describe_trade("offers", trade, game), ToastKind::Info)
        }
        GameEvent::TradeDeclined { trade } => (
            format!(
                "{} declined the trade with {}",
                name(&trade.to),
                name(&trade.from)
            ),
            ToastKind::Info,
        ),
        GameEvent::TradeWithdrawn { trade } => (
            format!(
                "{} withdrew the offer to {}",
                name(&trade.from),
                name(&trade.to)
            ),
            ToastKind::Info,
        ),
        GameEvent::TradeDone { trade } => (describe_trade("gave", trade, game), ToastKind::Success),
        GameEvent::CardDrawn { player, text, .. } => {
            (format!("{}: {text}", name(player)), ToastKind::Info)
        }
        GameEvent::FinePaid { player, amount } => (
            format!("{} paid ${amount}", name(player)),
            ToastKind::Warning,
        ),
        GameEvent::JailCardUsed { player } => (
            format!("{} used a card to leave jail", name(player)),
            ToastKind::Info,
        ),
        GameEvent::RentPaid {
            player,
            owner,
            amount,
        } => (
            format!("{} paid ${amount} rent to {}", name(player), name(owner)),
            ToastKind::Warning,
        ),
        GameEvent::TaxPaid { player, amount } => (
            format!("{} paid ${amount} tax", name(player)),
            ToastKind::Warning,
        ),
        GameEvent::SentToJail { player } => (
            format!("{} is going to jail!", name(player)),
            ToastKind::Danger,
        ),
        GameEvent::FreedFromJail { player } => {
            (format!("{} is out of jail", name(player)), ToastKind::Info)
        }
        GameEvent::WentBankrupt { player, .. } => {
            (format!("{} is bankrupt!", name(player)), ToastKind::Danger)
        }
        GameEvent::PlayerDisconnected { player } => (
            format!("{} lost the connection", name(player)),
            ToastKind::Warning,
        ),
        GameEvent::PlayerReconnected { player } => {
            (format!("{} is back", name(player)), ToastKind::Success)
        }
        GameEvent::PlayerLeft { player } => {
            (format!("{} left the game", name(player)), ToastKind::Danger)
        }
    })
}

fn describe_trade(verb: &str, trade: &Trade, game: &GameSnapshot) -> String {
    format!(
        "{} {verb} {} {} for {}",
        player_name(game, trade.from),
        player_name(game, trade.to),
        describe_items(&trade.give, game),
        describe_items(&trade.take, game)
    )
}

fn describe_items(items: &TradeItems, game: &GameSnapshot) -> String {
    let mut parts = vec![];
    if items.money > 0 {
        parts.push(format!("${}", items.money));
    }
    let tiles = items.tiles.iter().filter_map(|&tile| game.board.get(tile));
    let mut names: Vec<_> = tiles.map(|tile| tile_name(tile).to_owned()).collect();
    if names.len() > MOST_TILES {
        let hidden = names.len() - (MOST_TILES - 1);
        names.truncate(MOST_TILES - 1);
        names.push(format!("{hidden} more tiles"));
    }
    parts.extend(names);
    if items.jail_cards > 0 {
        parts.push(jail_cards(items.jail_cards));
    }
    match parts.pop() {
        None => "nothing".to_owned(),
        Some(last) if parts.is_empty() => last,
        Some(last) => format!("{} and {last}", parts.join(", ")),
    }
}

pub(crate) fn jail_cards(count: u8) -> String {
    match count {
        1 => "a jail card".to_owned(),
        count => format!("{count} jail cards"),
    }
}

pub(crate) fn describe_rejection(reason: Rejection) -> String {
    let text = match reason {
        Rejection::IncompatibleVersion => "This version of the game doesn't match the server's",
        Rejection::InvalidName => {
            return format!("Please enter a name of 1 to {MAX_NAME_LENGTH} characters")
        }
        Rejection::AlreadyInQueue => "You are already waiting for a game",
        Rejection::AlreadyInRoom => "You are already in a private game",
        Rejection::AlreadyInGame => "You are already in a game",
        Rejection::NoSuchRoom => "There is no game with this code",
        Rejection::RoomFull => {
            return format!("This game is full ({} players)", PLAYERS_PER_GAME.end())
        }
        Rejection::RoomStarted => "This game has already started",
        Rejection::NotInRoom => "You are not in a private game any more",
        Rejection::NotHost => "Only the host can do that",
        Rejection::NoSuchComputer => "This computer player is gone already",
        Rejection::NotEnoughPlayers => {
            return format!("It takes at least {} players", PLAYERS_PER_GAME.start())
        }
        Rejection::NotInGame => "You are not in a game any more",
        Rejection::NotYourTurn => "It is not your turn",
        Rejection::NotNow => "You can't do that right now",
        Rejection::CannotAfford => "You can't afford this",
        Rejection::GameOver => "The game is over",
        Rejection::NotYours => "This isn't yours",
        Rejection::CannotBuildHere => "You can't build here",
        Rejection::NeedsFullSet => "You need every tile of this color to build",
        Rejection::BuildEvenly => "Houses have to be spread evenly over a color",
        Rejection::NoHouses => "There are no houses to sell here",
        Rejection::HasHouses => "Houses of this color have to be sold first",
        Rejection::IsMortgaged => "A tile of this color is mortgaged",
        Rejection::NotMortgaged => "This isn't mortgaged",
        Rejection::NotInJail => "You are not in jail",
        Rejection::NoJailCard => "You don't have a card to leave jail",
        Rejection::BidTooLow => {
            return format!("Someone was faster. Bid at least ${MIN_RAISE} more")
        }
        Rejection::AlreadyPassed => "You have passed already",
        Rejection::InvalidTrade => "This trade isn't possible",
        Rejection::TradeLeavesDebt => "After this trade, a debt could not be paid",
        Rejection::TooManyTrades => {
            return format!("You can only offer {TRADES_PER_TURN} trades per turn")
        }
        Rejection::NoSuchTrade => "This offer is gone",
        // These can only come from a bug in the client.
        Rejection::Malformed
        | Rejection::HelloExpected
        | Rejection::AlreadyIdentified
        | Rejection::InvalidPlayerCount => "The server did not understand that",
    };
    text.to_owned()
}

#[cfg(test)]
pub(crate) mod tests;
