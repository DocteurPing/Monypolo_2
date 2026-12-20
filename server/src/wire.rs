//! Turns what happens in a game into the messages the clients understand.

use crate::rules::Event;
use serde::Serialize;
use shared::action::{
    Action, BuyPropertyData, DiceRollData, PayRentData, PlayerAction, PlayerGoTileData,
    PlayerIdentifyData, PlayerPayTaxData,
};
use uuid::Uuid;

pub(crate) fn identify(player: Uuid) -> String {
    message(Action::Identify, player.to_string())
}

pub(crate) fn game_start(players: &[PlayerIdentifyData]) -> String {
    message(Action::GameStart, json(&players))
}

pub(crate) fn turn_started(player: Uuid) -> String {
    message(Action::PlayerTurn, player.to_string())
}

pub(crate) fn event(event: &Event) -> String {
    match *event {
        Event::TurnStarted { player } => turn_started(player),
        Event::DiceRolled {
            dice: (dice1, dice2),
            ..
        } => message(Action::Roll, json(&DiceRollData { dice1, dice2 })),
        Event::Moved { position, .. } => message(Action::Move, position.to_string()),
        Event::GoMoneyReceived { player, amount } => message(
            Action::PlayerGoTile,
            json(&PlayerGoTileData { player, amount }),
        ),
        Event::BuyOffered { player, position } => {
            message(Action::AskBuyProperty, buy_data(player, position))
        }
        Event::PropertyBought { player, position } => {
            message(Action::BuyProperty, buy_data(player, position))
        }
        Event::BuyDeclined { player } => message(Action::SkipBuyProperty, player.to_string()),
        Event::RentPaid {
            player,
            owner,
            amount,
        } => message(
            Action::PayRent,
            json(&PayRentData {
                rent: amount,
                owner,
                player,
            }),
        ),
        Event::TaxPaid { player, amount } => {
            message(Action::PayTax, json(&PlayerPayTaxData { player, amount }))
        }
        Event::SentToJail { player } => message(Action::GoToJail, player.to_string()),
        Event::FreedFromJail { player } => message(Action::FreeFromJail, player.to_string()),
        // The protocol has no message for a player leaving, nor for who takes
        // over the properties. To clients, both cases mean "this player is out".
        Event::WentBankrupt { player, .. } | Event::PlayerLeft { player } => {
            message(Action::PlayerBankrupt, player.to_string())
        }
        Event::GameOver { winner } => message(Action::GameOver, winner.to_string()),
    }
}

fn buy_data(player: Uuid, position: usize) -> String {
    json(&BuyPropertyData {
        position: position as u32,
        player,
    })
}

/// One message is one line of JSON.
fn message(action_type: Action, data: String) -> String {
    let mut line = json(&PlayerAction {
        action_type,
        data: Some(data),
    });
    line.push('\n');
    line
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("protocol types always serialize")
}
