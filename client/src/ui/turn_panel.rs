//! The middle of the board: whose turn it is, the dice or the auction, and what
//! to do next.

use crate::game_state::{player_name, Center, GamesState};
use crate::ui::actions::{self, Action};
use crate::ui::board_tile::tile_name;
use crate::ui::buttons::{spawn_button, spawn_live_button, ActionButton, ButtonKind};
use crate::ui::live::{LiveText, ShownWhen};
use crate::ui::{fonts, theme, trade_panel};
use bevy::prelude::*;
use shared::protocol::{CardDeck, ClientMessage, GameSnapshot, Phase, JAIL_FINE, MIN_RAISE};
use std::time::Instant;

/// How long the dice tumble before they show what was rolled.
pub(crate) const DICE_SECONDS: f32 = 0.35;
const FACES_PER_SECOND: f32 = 16.0;

const DIE_SIZE: f32 = 46.0;
const PIP_SIZE: f32 = 9.0;
const BUTTON_SIZE: Vec2 = Vec2::new(150.0, 48.0);
/// How much more than the highest bid the buttons offer.
const RAISES: [u32; 3] = [MIN_RAISE, 50, 100];
/// How wide a name in a headline can be, in multiples of the font size.
const NAME_WIDTH: f32 = 8.0;
/// Trades have the least room, as they need the most of the board.
const TRADE_NAME_WIDTH: f32 = 6.5;
const CARD_WIDTH: f32 = 300.0;
const TIMER_WIDTH: f32 = 240.0;
/// From here on the timer is red.
const HURRY_SECONDS: f32 = 10.0;
/// The middle of the board is a bit below the middle of the window.
const BOARD_OFFSET: f32 = 26.0;

/// One of the seven places on a die where a pip can be.
#[derive(Component)]
pub(crate) struct Pip {
    /// The first or second die.
    die: usize,
    /// The faces that have a pip here.
    faces: &'static [u8],
}

/// Left, top (in fractions of the die), and the faces with a pip there.
const PIPS: [(f32, f32, &[u8]); 7] = [
    (0.25, 0.25, &[2, 3, 4, 5, 6]),
    (0.75, 0.25, &[4, 5, 6]),
    (0.25, 0.5, &[6]),
    (0.5, 0.5, &[1, 3, 5]),
    (0.75, 0.5, &[6]),
    (0.25, 0.75, &[4, 5, 6]),
    (0.75, 0.75, &[2, 3, 4, 5, 6]),
];

#[derive(Component)]
pub(crate) struct TimerBar;

pub(crate) fn spawn_turn_panel(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            padding: UiRect::top(Val::Px(BOARD_OFFSET)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        Name::new("TurnPanel"),
    ))
    .with_children(|panel| {
        panel.spawn((
            LiveText::new(|state| headline(state).unwrap_or_default()),
            theme::heading_font(26.0),
            TextColor(theme::COLOR_TEXT_PRIMARY),
        ));
        panel.spawn((
            LiveText::new(|state| detail(state).unwrap_or_default()),
            theme::body_font(15.0),
            TextColor(theme::COLOR_TEXT_SECONDARY),
            Node {
                margin: UiRect::top(Val::Px(theme::SPACING_XS)),
                ..default()
            },
        ));
        trade_panel::spawn_trade_panel(panel);
        // These keep their height when they are empty, so that nothing jumps
        // around from turn to turn.
        panel
            .spawn((
                row(DIE_SIZE, theme::SPACING_MD),
                ShownWhen::new(|state| matches!(state.center(), Center::Turn | Center::Over)),
            ))
            .with_children(spawn_dice);
        panel
            .spawn((
                row(DIE_SIZE, theme::SPACING_MD),
                ShownWhen::new(|state| state.center() == Center::Auction),
            ))
            .with_child((
                LiveText::new(|state| highest_bid(state).unwrap_or_default()),
                theme::heading_font(38.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
            ));
        panel
            .spawn(row(BUTTON_SIZE.y, theme::SPACING_MD))
            .with_children(spawn_actions);
        panel
            .spawn(row(20.0, theme::SPACING_MD))
            .with_children(spawn_timer);
        spawn_drawn_card(panel);
    });
}

fn row(height: f32, margin_top: f32) -> Node {
    Node {
        height: Val::Px(height),
        margin: UiRect::top(Val::Px(margin_top)),
        column_gap: Val::Px(theme::SPACING_SM),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn spawn_dice(dice: &mut ChildSpawnerCommands) {
    for die in 0..2 {
        dice.spawn((
            Node {
                width: Val::Px(DIE_SIZE),
                height: Val::Px(DIE_SIZE),
                border_radius: theme::panel_radius(),
                ..default()
            },
            BackgroundColor(theme::COLOR_TEXT_PRIMARY),
            ShownWhen::new(|state| state.last_dice.is_some()),
        ))
        .with_children(|face| {
            for (left, top, faces) in PIPS {
                face.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left * DIE_SIZE - PIP_SIZE / 2.0),
                        top: Val::Px(top * DIE_SIZE - PIP_SIZE / 2.0),
                        width: Val::Px(PIP_SIZE),
                        height: Val::Px(PIP_SIZE),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme::COLOR_BACKGROUND),
                    Pip { die, faces },
                ));
            }
        });
    }
}

fn spawn_actions(actions: &mut ChildSpawnerCommands) {
    type Possible = fn(&GamesState) -> Option<Action>;
    let before: [(&str, ButtonKind, Possible); 5] = [
        ("Roll (Space)", ButtonKind::Primary, actions::roll),
        ("Buy (B)", ButtonKind::Primary, actions::buy),
        ("Auction (N)", ButtonKind::Secondary, actions::decline),
        (
            "Use card (C)",
            ButtonKind::Secondary,
            actions::use_jail_card,
        ),
        ("Offer (Enter)", ButtonKind::Primary, actions::offer_trade),
    ];
    let after: [(&str, ButtonKind, Possible); 8] = [
        ("Pass (N)", ButtonKind::Secondary, actions::pass_auction),
        ("Trade (T)", ButtonKind::Secondary, actions::open_trade),
        (
            "Withdraw (T)",
            ButtonKind::Secondary,
            actions::withdraw_trade,
        ),
        ("Cancel (T)", ButtonKind::Secondary, actions::close_trade),
        ("Accept (Y)", ButtonKind::Primary, |state| {
            actions::answer_trade(state, true)
        }),
        ("Decline (N)", ButtonKind::Secondary, |state| {
            actions::answer_trade(state, false)
        }),
        ("Rematch", ButtonKind::Primary, |state| {
            let is_possible = state.winner().is_some() && !state.is_alone();
            is_possible.then_some(Action::Send(ClientMessage::Rematch))
        }),
        ("Menu", ButtonKind::Secondary, |state| {
            let is_over = state.winner().is_some();
            is_over.then_some(Action::Send(ClientMessage::LeaveGame))
        }),
    ];
    for (label, kind, action) in before {
        spawn_button(actions, label, kind, BUTTON_SIZE, ActionButton::new(action));
    }
    spawn_live_button(
        actions,
        "Pay",
        LiveText::new(|_| format!("Pay ${JAIL_FINE} (P)")),
        ButtonKind::Secondary,
        BUTTON_SIZE,
        ActionButton::new(actions::pay_jail_fine),
    );
    for raise in RAISES {
        let is_lowest = raise == MIN_RAISE;
        let label = LiveText::new(move |state| {
            let key = if is_lowest { " (B)" } else { "" };
            match actions::bid(state, raise) {
                Some(Action::Send(ClientMessage::Bid { amount })) => format!("Bid ${amount}{key}"),
                _ => String::new(),
            }
        });
        let kind = if is_lowest {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        };
        let action = ActionButton::new(move |state| actions::bid(state, raise));
        let name = format!("Bid +{raise}");
        spawn_live_button(actions, &name, label, kind, BUTTON_SIZE, action);
    }
    for (label, kind, action) in after {
        spawn_button(actions, label, kind, BUTTON_SIZE, ActionButton::new(action));
    }
}

/// What the last card said, below everything else. It takes no room, so that
/// the rest stays where it is.
fn spawn_drawn_card(panel: &mut ChildSpawnerCommands) {
    let deck = |state: &GamesState| match state.drawn_card.as_ref()?.deck {
        CardDeck::Chance => Some("Chance"),
        CardDeck::CommunityChest => Some("Community Chest"),
    };
    let anchor = Node {
        width: Val::Px(CARD_WIDTH),
        height: Val::Px(0.0),
        ..default()
    };
    panel.spawn(anchor).with_children(|anchor| {
        anchor
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(theme::SPACING_SM),
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(theme::SPACING_SM), Val::Px(theme::SPACING_XS)),
                    border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                    border_radius: theme::panel_radius(),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
                // Printed like the cards of the board game.
                BackgroundColor(theme::COLOR_DEED),
                BorderColor::all(theme::COLOR_DEED_EDGE),
                theme::deco_outline(),
                ShownWhen::new(|state| {
                    let has_room = matches!(state.center(), Center::Turn | Center::Auction);
                    has_room && state.drawn_card.is_some()
                }),
                Name::new("DrawnCard"),
            ))
            .with_children(|card| {
                card.spawn((
                    LiveText::new(move |state| {
                        let card = state.drawn_card.as_ref().zip(deck(state));
                        card.map_or_else(String::new, |(card, deck)| {
                            let player = fonts::fit_width(&card.player, 11.0);
                            format!("{deck}, drawn by {player}")
                        })
                    }),
                    theme::body_font(12.0),
                    TextColor(theme::COLOR_DEED_INK_SECONDARY),
                    TextLayout::justify(Justify::Center),
                ));
                card.spawn((
                    LiveText::new(|state| {
                        let card = state.drawn_card.as_ref();
                        card.map_or_else(String::new, |card| card.text.clone())
                    }),
                    theme::body_font(14.0),
                    TextColor(theme::COLOR_DEED_INK),
                    TextLayout::justify(Justify::Center),
                ));
            });
    });
}

fn spawn_timer(timer: &mut ChildSpawnerCommands) {
    timer
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(theme::SPACING_SM),
                ..default()
            },
            ShownWhen::new(|state| state.game.is_some() && state.winner().is_none()),
        ))
        .with_children(|timer| {
            timer
                .spawn((
                    Node {
                        width: Val::Px(TIMER_WIDTH),
                        height: Val::Px(4.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme::COLOR_PANEL_BORDER),
                ))
                .with_child((
                    Node {
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(theme::COLOR_ACCENT),
                    TimerBar,
                ));
            timer.spawn((
                LiveText::new(|state| format!("{:>2}s", state.time_left(Instant::now()).as_secs())),
                theme::body_font(13.0),
                TextColor(theme::COLOR_TEXT_SECONDARY),
            ));
        });
}

pub(crate) fn timer_system(
    state: Res<GamesState>,
    mut bars: Query<(&mut Node, &mut BackgroundColor), With<TimerBar>>,
) {
    let left = state.time_left(Instant::now()).as_secs_f32();
    let total = state.turn_length.as_secs_f32().max(1.0);
    for (mut node, mut color) in &mut bars {
        node.width = Val::Percent(100.0 * left / total);
        color.0 = if left < HURRY_SECONDS {
            theme::COLOR_DANGER
        } else {
            theme::COLOR_ACCENT
        };
    }
}

/// Shows the last roll, after letting the dice tumble for a moment.
pub(crate) fn dice_system(
    time: Res<Time>,
    state: Res<GamesState>,
    mut shown_roll: Local<usize>,
    mut tumbling: Local<f32>,
    mut pips: Query<(&Pip, &mut Visibility)>,
) {
    let Some((first, second)) = state.last_dice else {
        *shown_roll = 0; // A new game starts counting again.
        return;
    };
    if *shown_roll != state.rolls {
        *shown_roll = state.rolls;
        *tumbling = DICE_SECONDS;
    }
    *tumbling -= time.delta_secs();
    for (pip, mut visibility) in &mut pips {
        let face = if *tumbling > 0.0 {
            // Looks random enough for a third of a second.
            let step = (*tumbling * FACES_PER_SECOND) as usize;
            ((step * 4 + pip.die * 3) % 7 % 6) as u8 + 1
        } else {
            [first, second][pip.die]
        };
        visibility.set_if_neq(if pip.faces.contains(&face) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// The name, or its start if it is long.
fn short_name(name: &str) -> String {
    fonts::fit_width(name, NAME_WIDTH)
}

/// Whose turn it is, or what they have to decide.
fn headline(state: &GamesState) -> Option<String> {
    let game = state.game.as_ref()?;
    let current = game.player(game.current_player)?;
    let is_mine = current.id == state.id;
    Some(match (state.center(), &game.phase) {
        (_, Phase::Over { winner }) if *winner == state.id => "You win!".to_owned(),
        (_, Phase::Over { winner }) => {
            format!("{} wins!", short_name(player_name(game, *winner)))
        }
        (_, Phase::Auction { position, .. }) => {
            format!("Auction: {}", tile_name(game.board.get(*position)?))
        }
        (Center::TradeOffer, _) => {
            format!(
                "Offer from {}",
                fonts::fit_width(&current.name, TRADE_NAME_WIDTH)
            )
        }
        (Center::TradeDraft, _) => {
            let partner = player_name(game, state.trade_draft.as_ref()?.partner);
            format!("Trade with {}", fonts::fit_width(partner, TRADE_NAME_WIDTH))
        }
        (_, Phase::AwaitingPayment { amount, creditor }) if is_mine => match creditor {
            Some(creditor) => {
                format!(
                    "You owe {} ${amount}",
                    short_name(player_name(game, *creditor))
                )
            }
            None => format!("You have to pay ${amount}"),
        },
        (_, Phase::AwaitingBuyDecision) if is_mine => format!("Buy {}?", offered_tile(game)?.0),
        _ if is_mine => "Your turn".to_owned(),
        _ => format!("{}'s turn", short_name(&current.name)),
    })
}

fn detail(state: &GamesState) -> Option<String> {
    if state.is_offline {
        return Some("The connection was lost. Trying to get back...".to_owned());
    }
    let game = state.game.as_ref()?;
    let me = state.me()?;
    Some(match state.center() {
        Center::Over if state.is_alone() => "The other players have left".to_owned(),
        Center::Over => match state.rematch {
            Some((ready, players)) if ready > 0 => {
                format!("{ready} of {players} players want a rematch")
            }
            _ => "Play again?".to_owned(),
        },
        _ if me.is_out => "You are bankrupt, but you can keep watching".to_owned(),
        Center::Auction => auction_detail(state)?,
        // What both players have is on the slips already.
        Center::TradeOffer => "The tiles in this offer are marked on the board".to_owned(),
        Center::TradeDraft => draft_detail(state)?,
        Center::Turn if game.current_player == me.id => my_turn_detail(state)?,
        Center::Turn => their_turn_detail(state)?,
    })
}

/// What is still missing before the trade can be offered.
fn draft_detail(state: &GamesState) -> Option<String> {
    let draft = state.trade_draft.as_ref()?;
    let partner = short_name(player_name(state.game.as_ref()?, draft.partner));
    Some(match (draft.give.is_empty(), draft.take.is_empty()) {
        (true, true) => "Choose what you give, and what you get for it".to_owned(),
        (true, false) => format!("Add what you give {partner} for it"),
        (false, true) => format!("Add what you want from {partner} in return"),
        (false, false) => "Ready to offer. Click a line to take it out.".to_owned(),
    })
}

fn my_turn_detail(state: &GamesState) -> Option<String> {
    let game = state.game.as_ref()?;
    let me = state.me()?;
    if let Some(trade) = &game.trade {
        let partner = short_name(player_name(game, trade.to));
        return Some(format!(
            "{partner} is looking at your offer. It ends when you go on."
        ));
    }
    Some(match game.phase {
        Phase::AwaitingPayment { .. } => format!(
            "You have ${}. Click your tiles to mortgage them or sell houses.",
            me.money
        ),
        Phase::AwaitingBuyDecision => {
            let price = offered_tile(game)?.1;
            if price > me.money {
                format!(
                    "It costs ${price}, but you have ${}. Click your tiles to raise money.",
                    me.money
                )
            } else {
                format!("It costs ${price}. You have ${}.", me.money)
            }
        }
        _ if me.jail_turns == 1 => {
            format!("Your last try in jail: without a double you pay ${JAIL_FINE}")
        }
        _ if me.jail_turns > 0 => "You are in jail. Roll a double to get out.".to_owned(),
        _ if state.rolls_again => "You rolled a double. Roll again!".to_owned(),
        _ => "Roll the dice".to_owned(),
    })
}

fn their_turn_detail(state: &GamesState) -> Option<String> {
    let game = state.game.as_ref()?;
    let current = game.player(game.current_player)?;
    if !current.is_connected {
        return Some("They lost the connection".to_owned());
    }
    if let Some(trade) = &game.trade {
        let partner = short_name(player_name(game, trade.to));
        return Some(format!("Waiting for {partner} to answer an offer"));
    }
    Some(match game.phase {
        Phase::AwaitingBuyDecision => {
            format!("Thinking about buying {}", offered_tile(game)?.0)
        }
        Phase::AwaitingPayment { amount, .. } => format!("Has to raise ${amount}"),
        _ if state.rolls_again => "Rolled a double, and goes again".to_owned(),
        _ => "About to roll the dice".to_owned(),
    })
}

fn highest_bid(state: &GamesState) -> Option<String> {
    match state.game.as_ref()?.phase {
        Phase::Auction { bid: 0, .. } => Some("No bids yet".to_owned()),
        Phase::Auction { bid, .. } => Some(format!("${bid}")),
        _ => None,
    }
}

fn auction_detail(state: &GamesState) -> Option<String> {
    let game = state.game.as_ref()?;
    let Phase::Auction {
        bid,
        bidder,
        passed,
        ..
    } = &game.phase
    else {
        return None;
    };
    let me = state.me()?;
    let leader = match bidder {
        Some(bidder) if *bidder == me.id => return Some("You have the highest bid".to_owned()),
        Some(bidder) => format!("{} has the highest bid.", player_name(game, *bidder)),
        None => "Anyone can bid.".to_owned(),
    };
    Some(if passed.contains(&me.id) {
        format!("{leader} You passed.")
    } else if me.money < bid + MIN_RAISE {
        format!("{leader} You only have ${}.", me.money)
    } else {
        format!("{leader} You have ${}.", me.money)
    })
}

/// The name and price of the tile the current player can buy.
fn offered_tile(game: &GameSnapshot) -> Option<(&str, u32)> {
    let position = game.player(game.current_player)?.position;
    let tile = game.board.get(position)?;
    Some((tile_name(tile), tile.price()?))
}

#[cfg(test)]
mod tests;
