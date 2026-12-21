//! Both sides of a trade, seen from this player: either one they are putting
//! together, or one that someone offers them. Each side is a slip of cream
//! paper, like the title deeds that change hands, headed in the color of the
//! player who gives it.

use crate::game_state::{player_name, Center, GamesState};
use crate::trade_draft::Side;
use crate::ui::actions::{self, Action};
use crate::ui::board_tile::{initial, short_name, tile_color};
use crate::ui::buttons::{spawn_live_button, ActionButton, ButtonKind};
use crate::ui::live::{LiveBackground, LiveKind, LiveText, LiveTextColor, ShownWhen};
use crate::ui::scoreboard::spawn_badge;
use crate::ui::{fonts, theme};
use bevy::prelude::*;
use shared::estate;
use shared::protocol::{GameSnapshot, TradeItems, PLAYERS_PER_GAME};
use uuid::Uuid;

const SLIP_WIDTH: f32 = 232.0;
const SLIP_GAP: f32 = 16.0;
const SLIP_PADDING: f32 = 8.0;
const SLIP_BORDER: f32 = 1.0;
const BAND_HEIGHT: f32 = 24.0;
/// More lines than this are only counted. Offers have more room, as they have
/// no buttons for the money.
const DRAFT_LINES: usize = 4;
const OFFER_LINES: usize = 6;
const LINE_HEIGHT: f32 = 19.0;
const LINE_PADDING: f32 = 4.0;
const LINE_FONT_SIZE: f32 = 13.0;
const VALUE_FONT_SIZE: f32 = 12.0;
const LINE_GAP: f32 = 6.0;
const SWATCH_SIZE: f32 = 10.0;
const STEP_BUTTON: Vec2 = Vec2::new(40.0, 24.0);
/// Between the lines and the money.
const RULE_SPACE: f32 = 5.0;
const CHIP_HEIGHT: f32 = 24.0;
/// How wide names can be, in multiples of the font size.
const CHIP_NAME_WIDTH: f32 = 5.5;
const BAND_NAME_WIDTH: f32 = 6.5;
const NOTE_NAME_WIDTH: f32 = 7.0;
/// The widest text on the right of a line.
const WIDEST_VALUE: &str = "mortgaged";

/// The width that the lines have inside a slip.
const LINE_WIDTH: f32 = SLIP_WIDTH - 2.0 * (SLIP_PADDING + SLIP_BORDER);
/// Draft and offer slips are equally high, so that nothing jumps around.
const BODY_HEIGHT: f32 = {
    let draft = DRAFT_LINES as f32 * LINE_HEIGHT + 2.0 * RULE_SPACE + 1.0 + STEP_BUTTON.y;
    let offer = OFFER_LINES as f32 * LINE_HEIGHT;
    if draft > offer {
        draft
    } else {
        offer
    }
};

fn is_shown(state: &GamesState) -> bool {
    matches!(state.center(), Center::TradeDraft | Center::TradeOffer)
}

fn is_draft(state: &GamesState) -> bool {
    state.center() == Center::TradeDraft
}

pub(crate) fn spawn_trade_panel(panel: &mut ChildSpawnerCommands) {
    spawn_partners(panel);
    panel
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(SLIP_GAP - theme::SPACING_XS)),
                column_gap: Val::Px(SLIP_GAP),
                ..default()
            },
            ShownWhen::new(is_shown),
            Name::new("TradePanel"),
        ))
        .with_children(|slips| {
            for side in [Side::Give, Side::Take] {
                spawn_slip(slips, side);
            }
        });
}

/// One chip for each player that this one could trade with, when there is a
/// choice.
fn spawn_partners(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(theme::SPACING_SM)),
                column_gap: Val::Px(theme::SPACING_SM),
                ..default()
            },
            ShownWhen::new(|state| (0..*PLAYERS_PER_GAME.end()).any(|seat| has_chip(state, seat))),
            Name::new("Partners"),
        ))
        .with_children(|chips| {
            for seat in 0..*PLAYERS_PER_GAME.end() {
                spawn_chip(chips, seat);
            }
        });
}

fn has_chip(state: &GamesState, seat: usize) -> bool {
    actions::choose_partner(state, seat).is_some()
}

fn spawn_chip(chips: &mut ChildSpawnerCommands, seat: usize) {
    let player = move |state: &GamesState| state.game.as_ref()?.players.get(seat).cloned();
    chips
        .spawn((
            Button,
            Node {
                height: Val::Px(CHIP_HEIGHT),
                padding: UiRect::new(Val::Px(5.0), Val::Px(12.0), Val::ZERO, Val::ZERO),
                column_gap: Val::Px(LINE_GAP),
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme::COLOR_PANEL),
            BorderColor::all(theme::COLOR_PANEL_BORDER),
            ButtonKind::Secondary,
            LiveKind::new(move |state| {
                let partner = state.trade_draft.as_ref().map(|draft| draft.partner);
                let is_chosen = partner.is_some() && partner == player(state).map(|p| p.id);
                if is_chosen {
                    ButtonKind::Selected
                } else {
                    ButtonKind::Secondary
                }
            }),
            ActionButton::new(move |state| actions::choose_partner(state, seat)),
            Name::new(format!("Partner {seat}")),
        ))
        .with_children(|chip| {
            let letter = LiveText::new(move |state| {
                player(state).map_or_else(String::new, |player| initial(&player.name))
            });
            spawn_badge(chip, seat, letter);
            chip.spawn((
                LiveText::new(move |state| {
                    let name = player(state).map(|player| player.name);
                    name.map_or_else(String::new, |name| fonts::fit_width(&name, CHIP_NAME_WIDTH))
                }),
                theme::strong_font(13.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
                TextLayout::no_wrap(),
            ));
        });
}

fn spawn_slip(slips: &mut ChildSpawnerCommands, side: Side) {
    let color = move |state: &GamesState| {
        let seat = giver(state, side).and_then(|giver| seat_of(state, giver));
        seat.map_or(theme::COLOR_DEED_EDGE, theme::player_color)
    };
    let ink = move |state: &GamesState| theme::ink_for(color(state));
    slips
        .spawn((
            Node {
                width: Val::Px(SLIP_WIDTH),
                border: UiRect::all(Val::Px(SLIP_BORDER)),
                border_radius: theme::panel_radius(),
                flex_direction: FlexDirection::Column,
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(theme::COLOR_DEED),
            BorderColor::all(theme::COLOR_DEED_EDGE),
            theme::deco_outline(),
            Name::new(format!("{side:?}Slip")),
        ))
        .with_children(|slip| {
            slip.spawn((
                Node {
                    height: Val::Px(BAND_HEIGHT),
                    padding: UiRect::horizontal(Val::Px(SLIP_PADDING)),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                LiveBackground::new(color),
            ))
            .with_children(|band| {
                band.spawn((
                    LiveText::new(move |state| title(state, side).unwrap_or_default()),
                    theme::heading_font(13.0),
                    LiveTextColor::new(ink),
                    TextLayout::no_wrap(),
                ));
                // What the giver has, which is as much money as they can give.
                band.spawn((
                    LiveText::new(move |state| {
                        let money = giver(state, side).and_then(|giver| money_of(state, giver));
                        money.map_or_else(String::new, |money| match side {
                            Side::Give => format!("you have ${money}"),
                            Side::Take => format!("has ${money}"),
                        })
                    }),
                    theme::body_font(VALUE_FONT_SIZE),
                    LiveTextColor::new(ink),
                    TextLayout::no_wrap(),
                ));
            });
            slip.spawn(Node {
                min_height: Val::Px(BODY_HEIGHT + 2.0 * SLIP_PADDING),
                padding: UiRect::all(Val::Px(SLIP_PADDING)),
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|body| {
                body.spawn(Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|lines| {
                    for index in 0..OFFER_LINES {
                        spawn_line(lines, side, index);
                    }
                });
                spawn_money(body, side);
            });
        });
}

/// Who hands over what is on this side.
fn giver(state: &GamesState, side: Side) -> Option<Uuid> {
    match (side, state.center()) {
        (Side::Give, Center::TradeDraft | Center::TradeOffer) => Some(state.id),
        (Side::Take, Center::TradeDraft) => Some(state.trade_draft.as_ref()?.partner),
        (Side::Take, Center::TradeOffer) => Some(state.game.as_ref()?.trade.as_ref()?.from),
        _ => None,
    }
}

fn seat_of(state: &GamesState, player: Uuid) -> Option<usize> {
    let players = &state.game.as_ref()?.players;
    players.iter().position(|p| p.id == player)
}

fn money_of(state: &GamesState, player: Uuid) -> Option<u32> {
    Some(state.game.as_ref()?.player(player)?.money)
}

fn title(state: &GamesState, side: Side) -> Option<String> {
    Some(match side {
        Side::Give => "You give".to_owned(),
        Side::Take => {
            let name = player_name(state.game.as_ref()?, giver(state, side)?);
            format!("{} gives", fonts::fit_width(name, BAND_NAME_WIDTH))
        }
    })
}

/// Money only goes one way, so it is in the slip of whoever gives it. Only for
/// putting a trade together: offers have a line with the money.
fn spawn_money(body: &mut ChildSpawnerCommands, side: Side) {
    let spawn_step = |row: &mut ChildSpawnerCommands, by: i32| {
        let name = format!("{side:?} {by:+}");
        let label = format!("{}{}", if by < 0 { "\u{2212}" } else { "+" }, by.abs());
        let label = LiveText::new(move |_| label.clone());
        let action = ActionButton::new(move |_| Some(Action::ChangeMoney(side, by)));
        spawn_live_button(row, &name, label, ButtonKind::Paper, STEP_BUTTON, action);
    };
    let money = move |state: &GamesState| {
        let draft = state.trade_draft.as_ref();
        draft.map_or(0, |draft| draft.items(side).money)
    };
    body.spawn((
        Node {
            margin: UiRect::top(Val::Px(RULE_SPACE)),
            padding: UiRect::top(Val::Px(RULE_SPACE)),
            border: UiRect::top(Val::Px(1.0)),
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        },
        BorderColor::all(theme::COLOR_DEED_EDGE.with_alpha(0.5)),
        ShownWhen::new(is_draft),
    ))
    .with_children(|row| {
        spawn_step(row, -100);
        spawn_step(row, -10);
        row.spawn((
            LiveText::new(move |state| format!("${}", money(state))),
            theme::heading_font(15.0),
            LiveTextColor::new(move |state| {
                if money(state) > 0 {
                    theme::COLOR_DEED_INK
                } else {
                    theme::COLOR_DEED_INK_SECONDARY
                }
            }),
            TextLayout::no_wrap(),
        ));
        spawn_step(row, 10);
        spawn_step(row, 100);
    });
}

/// A line is a button when clicking it does something, and plain text
/// otherwise. Both look the same.
fn spawn_line(lines: &mut ChildSpawnerCommands, side: Side, index: usize) {
    let line = move |state: &GamesState| lines_of(state, side).into_iter().nth(index);
    lines
        .spawn((
            Button,
            Node {
                width: Val::Px(LINE_WIDTH),
                height: Val::Px(LINE_HEIGHT),
                padding: UiRect::horizontal(Val::Px(LINE_PADDING)),
                column_gap: Val::Px(LINE_GAP),
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            ButtonKind::Paper,
            ActionButton::new(move |state| line(state)?.action),
            Name::new(format!("{side:?} line {index}")),
        ))
        .with_children(|row| spawn_line_parts(row, line, false));
    lines
        .spawn((
            Node {
                width: Val::Px(LINE_WIDTH),
                min_height: Val::Px(LINE_HEIGHT),
                padding: UiRect::horizontal(Val::Px(LINE_PADDING)),
                column_gap: Val::Px(LINE_GAP),
                align_items: AlignItems::Center,
                ..default()
            },
            ShownWhen::new(move |state| line(state).is_some_and(|line| line.action.is_none())),
        ))
        .with_children(|row| spawn_line_parts(row, line, true));
}

fn spawn_line_parts(
    row: &mut ChildSpawnerCommands,
    line: impl Fn(&GamesState) -> Option<Line> + Copy + Send + Sync + 'static,
    can_wrap: bool,
) {
    row.spawn((
        Node {
            width: Val::Px(SWATCH_SIZE),
            height: Val::Px(SWATCH_SIZE),
            flex_shrink: 0.0,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(2.0)),
            ..default()
        },
        BorderColor::all(theme::COLOR_DEED_INK.with_alpha(0.35)),
        LiveBackground::new(move |state| {
            let swatch = line(state).and_then(|line| line.swatch);
            swatch.unwrap_or(Color::NONE)
        }),
        ShownWhen::new(move |state| line(state).is_some_and(|line| line.swatch.is_some())),
    ));
    let mut text = row.spawn((
        Node {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            ..default()
        },
        LiveText::new(move |state| line(state).map_or_else(String::new, |line| line.text)),
        theme::body_font(LINE_FONT_SIZE),
        LiveTextColor::new(move |state| line(state).map_or(Color::NONE, |line| line.look.ink())),
    ));
    if !can_wrap {
        text.insert(TextLayout::no_wrap());
    }
    row.spawn((
        LiveText::new(move |state| line(state).map_or_else(String::new, |line| line.value)),
        theme::body_font(VALUE_FONT_SIZE),
        LiveTextColor::new(move |state| {
            line(state).map_or(Color::NONE, |line| line.look.value_ink())
        }),
        TextLayout::no_wrap(),
    ));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Item,
    /// Earns nothing until it is paid back.
    Mortgaged,
    /// Something that can be added.
    Add,
    /// Says what is there instead of things.
    Note,
}

impl Look {
    fn ink(self) -> Color {
        match self {
            Look::Item | Look::Mortgaged => theme::COLOR_DEED_INK,
            Look::Add => theme::COLOR_DEED_ACCENT,
            Look::Note => theme::COLOR_DEED_INK_SECONDARY,
        }
    }

    fn value_ink(self) -> Color {
        match self {
            Look::Item => theme::COLOR_DEED_INK,
            _ => theme::COLOR_DEED_INK_SECONDARY,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Line {
    text: String,
    /// What a tile costs, or how much money.
    value: String,
    /// The color of the tile, to recognise sets.
    swatch: Option<Color>,
    look: Look,
    /// What clicking it does.
    action: Option<Action>,
}

impl Line {
    fn note(text: impl Into<String>) -> Self {
        Line {
            text: text.into(),
            value: String::new(),
            swatch: None,
            look: Look::Note,
            action: None,
        }
    }
}

/// What this player gives or gets.
fn items(state: &GamesState, side: Side) -> Option<&TradeItems> {
    match state.center() {
        Center::TradeDraft => Some(state.trade_draft.as_ref()?.items(side)),
        Center::TradeOffer => {
            let trade = state.game.as_ref()?.trade.as_ref()?;
            // It was put together from the other side.
            Some(match side {
                Side::Give => &trade.take,
                Side::Take => &trade.give,
            })
        }
        _ => None,
    }
}

fn lines_of(state: &GamesState, side: Side) -> Vec<Line> {
    let (Some(game), Some(items), Some(giver)) =
        (&state.game, items(state, side), giver(state, side))
    else {
        return vec![];
    };
    let is_draft = is_draft(state);
    // Clicking a thing in a trade that is being put together takes it out.
    let remove = |action| is_draft.then_some(action);
    let mut lines = vec![];
    // While putting a trade together, the money has buttons of its own.
    if !is_draft && items.money > 0 {
        lines.push(Line {
            text: "Money".to_owned(),
            value: format!("${}", items.money),
            swatch: Some(theme::COLOR_HOUSE),
            look: Look::Item,
            action: None,
        });
    }
    if items.jail_cards > 0 {
        lines.push(Line {
            text: jail_cards(items.jail_cards),
            value: String::new(),
            swatch: Some(theme::COLOR_INFO),
            look: Look::Item,
            action: remove(Action::ToggleJailCard(side)),
        });
    }
    let tiles = items.tiles.iter();
    lines.extend(tiles.filter_map(|&position| {
        let tile = game.board.get(position)?;
        let (value, look) = if tile.is_mortgaged() {
            (WIDEST_VALUE.to_owned(), Look::Mortgaged)
        } else {
            let price = tile.price().map(|price| format!("${price}"));
            (price.unwrap_or_default(), Look::Item)
        };
        Some(Line {
            text: short_name(tile),
            value,
            swatch: Some(tile_color(tile)),
            look,
            action: remove(Action::ToggleTile(position)),
        })
    }));
    if lines.is_empty() {
        lines.push(Line::note(if is_draft {
            how_to_add(game, side, giver)
        } else {
            "Nothing".to_owned()
        }));
    }
    let add = is_draft
        .then(|| actions::add_jail_card(state, side))
        .flatten()
        .map(|action| Line {
            text: match side {
                Side::Give => "Add your jail card",
                Side::Take => "Add their jail card",
            }
            .to_owned(),
            value: String::new(),
            swatch: Some(theme::COLOR_INFO),
            look: Look::Add,
            action: Some(action),
        });
    let most = if is_draft { DRAFT_LINES } else { OFFER_LINES } - usize::from(add.is_some());
    if lines.len() > most {
        let hidden = lines.len() - (most - 1);
        lines.truncate(most - 1);
        lines.push(Line::note(format!("and {hidden} more")));
    }
    lines.extend(add);
    lines
}

fn jail_cards(count: u8) -> String {
    if count == 1 {
        "Jail card".to_owned()
    } else {
        format!("{count} jail cards")
    }
}

/// Says what goes on an empty side, and how.
fn how_to_add(game: &GameSnapshot, side: Side, giver: Uuid) -> String {
    let has_tiles =
        (0..game.board.len()).any(|tile| estate::check_tradable(&game.board, tile, giver).is_ok());
    let name = fonts::fit_width(player_name(game, giver), NOTE_NAME_WIDTH);
    match (side, has_tiles) {
        (Side::Give, true) => "Click your tiles on the board to add them".to_owned(),
        (Side::Give, false) => "You have no tiles to trade".to_owned(),
        (Side::Take, true) => format!("Click the tiles of {name} on the board"),
        (Side::Take, false) => format!("{name} has no tiles to trade"),
    }
}

/// The name of the button of the line with this text.
#[cfg(test)]
pub(crate) fn line_button(state: &GamesState, side: Side, text: &str) -> String {
    let index = lines_of(state, side)
        .iter()
        .position(|line| line.text == text);
    format!("{side:?} line {}", index.expect(text))
}

#[cfg(test)]
mod tests;
