use crate::{rules::Event, wire};
use shared::action::{Action, PayRentData, PlayerAction};
use uuid::Uuid;

#[test]
fn a_message_is_one_line_of_json() {
    let player = Uuid::new_v4();
    assert_eq!(
        wire::identify(player),
        format!("{{\"action_type\":\"Identify\",\"data\":\"{player}\"}}\n")
    );
}

#[test]
fn events_carry_their_data() {
    let (player, owner) = (Uuid::new_v4(), Uuid::new_v4());
    let line = wire::event(&Event::RentPaid {
        player,
        owner,
        amount: 25,
    });
    let message: PlayerAction = serde_json::from_str(&line).unwrap();
    assert!(matches!(message.action_type, Action::PayRent));
    let data: PayRentData = serde_json::from_str(&message.data.unwrap()).unwrap();
    assert_eq!((data.player, data.owner, data.rent), (player, owner, 25));
}

#[test]
fn a_player_who_left_is_shown_as_bankrupt() {
    let player = Uuid::new_v4();
    let line = wire::event(&Event::PlayerLeft { player });
    let message: PlayerAction = serde_json::from_str(&line).unwrap();
    assert!(matches!(message.action_type, Action::PlayerBankrupt));
    assert_eq!(message.data, Some(player.to_string()));
}
