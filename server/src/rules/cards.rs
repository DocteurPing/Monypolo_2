//! The Chance and Community Chest cards.

use super::{money::Bill, Game, Toll};
use rand::seq::SliceRandom;
use rand::Rng;
use shared::board::{Tile, HOTEL};
use shared::protocol::{CardDeck, GameEvent};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    Receive(u32),
    ReceiveFromEveryone(u32),
    Pay(u32),
    PayPerBuilding {
        house: u32,
        hotel: u32,
    },
    /// Moves forward, and over GO if necessary.
    MoveTo(usize),
    MoveBack(usize),
    NextRailroad,
    NextUtility,
    GoToJail,
    /// The player keeps this card until they need it.
    LeaveJail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Card {
    pub(super) text: &'static str,
    pub(super) effect: Effect,
}

const fn card(text: &'static str, effect: Effect) -> Card {
    Card { text, effect }
}

const LEAVE_JAIL: Card = card("Keep this card to leave jail for free.", Effect::LeaveJail);

pub(super) const CHANCE: [Card; 16] = [
    card("Go to GO.", Effect::MoveTo(0)),
    card("Go to Boardwalk.", Effect::MoveTo(39)),
    card("Go to Illinois Avenue.", Effect::MoveTo(24)),
    card("Go to St. Charles Place.", Effect::MoveTo(11)),
    card("Take a trip to the first railroad.", Effect::MoveTo(5)),
    card(
        "Go to the next railroad. The rent is doubled.",
        Effect::NextRailroad,
    ),
    card(
        "Catch a train at the next railroad. The rent is doubled.",
        Effect::NextRailroad,
    ),
    card(
        "Go to the next utility. The rent is 10 times the dice.",
        Effect::NextUtility,
    ),
    card("Go back three tiles.", Effect::MoveBack(3)),
    card("You were caught. Go to jail.", Effect::GoToJail),
    LEAVE_JAIL,
    card("Your shares did well. Receive $50.", Effect::Receive(50)),
    card("Your savings pay off. Receive $150.", Effect::Receive(150)),
    card("You drove too fast. Pay $15.", Effect::Pay(15)),
    card(
        "You treat your friends to dinner. Pay $50.",
        Effect::Pay(50),
    ),
    card(
        "Your buildings need repairs. Pay $25 per house and $100 per hotel.",
        Effect::PayPerBuilding {
            house: 25,
            hotel: 100,
        },
    ),
];

pub(super) const COMMUNITY_CHEST: [Card; 16] = [
    card("Go to GO.", Effect::MoveTo(0)),
    card("The police have questions. Go to jail.", Effect::GoToJail),
    LEAVE_JAIL,
    card(
        "The bank made a mistake. Receive $200.",
        Effect::Receive(200),
    ),
    card(
        "You sold an old painting. Receive $50.",
        Effect::Receive(50),
    ),
    card(
        "You saved for a holiday. Receive $100.",
        Effect::Receive(100),
    ),
    card("You paid too much tax. Receive $20.", Effect::Receive(20)),
    card("Your insurance pays. Receive $100.", Effect::Receive(100)),
    card(
        "Someone asked for your advice. Receive $25.",
        Effect::Receive(25),
    ),
    card(
        "You came second at karaoke. Receive $10.",
        Effect::Receive(10),
    ),
    card(
        "A distant aunt remembered you. Receive $100.",
        Effect::Receive(100),
    ),
    card(
        "It is your birthday. Receive $10 from everyone.",
        Effect::ReceiveFromEveryone(10),
    ),
    card("You visited the dentist. Pay $50.", Effect::Pay(50)),
    card("You broke a leg. Pay $100.", Effect::Pay(100)),
    card("New school books. Pay $50.", Effect::Pay(50)),
    card(
        "The street is being repaved. Pay $40 per house and $115 per hotel.",
        Effect::PayPerBuilding {
            house: 40,
            hotel: 115,
        },
    ),
];

/// The cards that are left, starting with the next one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Decks {
    pub(super) chance: VecDeque<Card>,
    pub(super) community_chest: VecDeque<Card>,
}

impl Decks {
    pub(crate) fn shuffled(rng: &mut impl Rng) -> Self {
        let mut shuffle = |mut cards: [Card; 16]| {
            cards.shuffle(rng);
            cards.into()
        };
        Self {
            chance: shuffle(CHANCE),
            community_chest: shuffle(COMMUNITY_CHEST),
        }
    }

    fn deck(&mut self, deck: CardDeck) -> &mut VecDeque<Card> {
        match deck {
            CardDeck::Chance => &mut self.chance,
            CardDeck::CommunityChest => &mut self.community_chest,
        }
    }

    /// Returns a card to leave jail with to the bottom of its deck.
    pub(super) fn put_back(&mut self, deck: CardDeck) {
        self.deck(deck).push_back(LEAVE_JAIL);
    }
}

impl Game {
    /// Has the current player draw a card and do what it says.
    pub(super) fn draw_card(
        &mut self,
        deck: CardDeck,
        dice_total: u8,
        events: &mut Vec<GameEvent>,
    ) {
        let cards = self.decks.deck(deck);
        let Some(card) = cards.pop_front() else {
            return;
        };
        if card.effect != Effect::LeaveJail {
            cards.push_back(card);
        }
        let player = self.current().id;
        events.push(GameEvent::CardDrawn {
            player,
            deck,
            text: card.text.to_owned(),
        });

        let tiles = self.board.len();
        let position = self.current().position;
        let steps_to = |target: usize| (target + tiles - position) % tiles;
        match card.effect {
            Effect::Receive(amount) => {
                self.current_mut().money += amount;
                events.push(GameEvent::PrizeReceived { player, amount });
            }
            Effect::ReceiveFromEveryone(amount) => self.receive_from_everyone(amount, events),
            Effect::Pay(amount) => self.charge(Bill::Fine(amount), events),
            Effect::PayPerBuilding { house, hotel } => {
                let own = self.board.iter().filter(|t| t.owner() == Some(player));
                let amount = own
                    .map(|tile| match tile.houses() {
                        HOTEL => hotel,
                        houses => house * u32::from(houses),
                    })
                    .sum();
                self.charge(Bill::Fine(amount), events);
            }
            Effect::MoveTo(target) => {
                self.advance(steps_to(target), events);
                self.resolve_tile(dice_total, Toll::Normal, events);
            }
            Effect::MoveBack(steps) => {
                // Going back over GO doesn't pay.
                let position = (position + tiles - steps % tiles) % tiles;
                self.current_mut().position = position;
                events.push(GameEvent::Moved { player, position });
                self.resolve_tile(dice_total, Toll::Normal, events);
            }
            Effect::NextRailroad => {
                let is_railroad = |tile: &Tile| matches!(tile, Tile::Railroad { .. });
                self.move_to_next(is_railroad, dice_total, Toll::Double, events);
            }
            Effect::NextUtility => {
                let is_utility = |tile: &Tile| matches!(tile, Tile::Utility { .. });
                self.move_to_next(is_utility, dice_total, Toll::TenTimesDice, events);
            }
            Effect::GoToJail => self.send_to_jail(events),
            Effect::LeaveJail => self.current_mut().jail_cards.push(deck),
        }
    }

    fn move_to_next(
        &mut self,
        is_target: impl Fn(&Tile) -> bool,
        dice_total: u8,
        toll: Toll,
        events: &mut Vec<GameEvent>,
    ) {
        let tiles = self.board.len();
        let position = self.current().position;
        let steps = (1..tiles).find(|step| is_target(&self.board[(position + step) % tiles]));
        if let Some(steps) = steps {
            self.advance(steps, events);
            self.resolve_tile(dice_total, toll, events);
        }
    }

    /// Nobody goes bankrupt over a gift: they give what they can.
    fn receive_from_everyone(&mut self, amount: u32, events: &mut Vec<GameEvent>) {
        let receiver = self.current().id;
        let mut total = 0;
        for player in &mut self.players {
            let amount = amount.min(player.money);
            if player.id != receiver && !player.is_out && amount > 0 {
                player.money -= amount;
                total += amount;
                events.push(GameEvent::GiftPaid {
                    player: player.id,
                    to: receiver,
                    amount,
                });
            }
        }
        self.current_mut().money += total;
    }
}
