//! Both sides of a trade, seen from this player: either one they are putting
//! together, or one that someone offers them.

use crate::descriptions::jail_cards;
use crate::game_state::{player_name, Center, GamesState};
use crate::trade_draft::Side;
use crate::ui::actions::{self, Action};
use crate::ui::board_tile::{short_name, tile_color};
use crate::ui::buttons::{spawn_live_button, ActionButton, ButtonKind};
use crate::ui::live::{LiveBackground, LiveText, ShownWhen};
use crate::ui::theme;
use bevy::prelude::*;
use shared::protocol::TradeItems;

const COLUMN_WIDTH: f32 = 216.0;
const COLUMN_GAP: f32 = 24.0;
/// More lines than this are only counted. Offers have more room, as they have
/// no buttons to change them.
const DRAFT_LINES: usize = 4;
const OFFER_LINES: usize = 7;
const LINE_HEIGHT: f32 = 17.0;
const LINE_FONT_SIZE: f32 = 13.0;
const LINE_GAP: f32 = 6.0;
const SWATCH_SIZE: f32 = 10.0;
const STEP_BUTTON: Vec2 = Vec2::new(38.0, 24.0);
const JAIL_CARD_BUTTON: Vec2 = Vec2::new(COLUMN_WIDTH, 24.0);

fn is_shown(state: &GamesState) -> bool {
    matches!(state.center(), Center::TradeDraft | Center::TradeOffer)
}

pub(crate) fn spawn_trade_panel(panel: &mut ChildSpawnerCommands) {
    panel
        .spawn((
            Node {
                margin: UiRect::top(Val::Px(theme::SPACING_SM)),
                column_gap: Val::Px(COLUMN_GAP),
                ..default()
            },
            ShownWhen::new(is_shown),
            Name::new("TradePanel"),
        ))
        .with_children(|columns| {
            for side in [Side::Give, Side::Take] {
                columns
                    .spawn(Node {
                        width: Val::Px(COLUMN_WIDTH),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(theme::SPACING_XS),
                        ..default()
                    })
                    .with_children(|column| spawn_side(column, side));
            }
        });
}

fn spawn_side(column: &mut ChildSpawnerCommands, side: Side) {
    let title = match side {
        Side::Give => "You give",
        Side::Take => "You get",
    };
    column.spawn((
        Text::new(title),
        theme::body_font(14.0),
        TextColor(theme::COLOR_TEXT_SECONDARY),
    ));
    spawn_money(column, side);
    spawn_live_button(
        column,
        &format!("{title} jail card"),
        LiveText::new(move |state| {
            let draft = state.trade_draft.as_ref();
            let has_card = draft.is_some_and(|draft| draft.items(side).jail_cards > 0);
            if has_card {
                "Remove the jail card"
            } else {
                "Add a jail card"
            }
            .to_owned()
        }),
        ButtonKind::Secondary,
        JAIL_CARD_BUTTON,
        ActionButton::new(move |state| actions::toggle_jail_card(state, side)),
    );
    column
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            min_height: Val::Px(DRAFT_LINES as f32 * LINE_HEIGHT),
            ..default()
        })
        .with_children(|lines| {
            for line in 0..OFFER_LINES {
                spawn_line(lines, side, line);
            }
        });
}

/// Only for putting a trade together: offers have a line with the money.
fn spawn_money(column: &mut ChildSpawnerCommands, side: Side) {
    let spawn_step = |row: &mut ChildSpawnerCommands, by: i32| {
        let name = format!("{side:?} {by:+}");
        let label = LiveText::new(move |_| format!("{by:+}"));
        let action = ActionButton::new(move |_| Some(Action::ChangeMoney(side, by)));
        let kind = ButtonKind::Secondary;
        spawn_live_button(row, &name, label, kind, STEP_BUTTON, action);
    };
    column
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            ShownWhen::new(|state| state.center() == Center::TradeDraft),
        ))
        .with_children(|row| {
            spawn_step(row, -100);
            spawn_step(row, -10);
            row.spawn((
                LiveText::new(move |state| {
                    let draft = state.trade_draft.as_ref();
                    format!("${}", draft.map_or(0, |draft| draft.items(side).money))
                }),
                theme::body_font(15.0),
                TextColor(theme::COLOR_TEXT_PRIMARY),
            ));
            spawn_step(row, 10);
            spawn_step(row, 100);
        });
}

/// Has the color of the tile next to it, to recognise sets.
fn spawn_line(lines: &mut ChildSpawnerCommands, side: Side, index: usize) {
    let text = move |state: &GamesState| lines_of(state, side).into_iter().nth(index);
    lines
        .spawn((
            Node {
                height: Val::Px(LINE_HEIGHT),
                column_gap: Val::Px(LINE_GAP),
                align_items: AlignItems::Center,
                ..default()
            },
            ShownWhen::new(move |state| text(state).is_some()),
        ))
        .with_children(|line| {
            line.spawn((
                Node {
                    width: Val::Px(SWATCH_SIZE),
                    height: Val::Px(SWATCH_SIZE),
                    flex_shrink: 0.0,
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BorderColor::all(theme::COLOR_PANEL_BORDER),
                LiveBackground::new(move |state| {
                    let color = text(state).and_then(|line| line.color);
                    color.unwrap_or(Color::NONE)
                }),
                ShownWhen::new(move |state| text(state).is_some_and(|line| line.color.is_some())),
            ));
            line.spawn((
                LiveText::new(move |state| text(state).map_or_else(String::new, |line| line.text)),
                theme::body_font(LINE_FONT_SIZE),
                TextColor(theme::COLOR_TEXT_PRIMARY),
                TextLayout::no_wrap(),
            ));
        });
}

struct Line {
    text: String,
    /// Only for tiles.
    color: Option<Color>,
}

impl Line {
    fn note(text: impl Into<String>) -> Self {
        Line {
            text: text.into(),
            color: None,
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
    let (Some(game), Some(items)) = (&state.game, items(state, side)) else {
        return vec![];
    };
    let mut lines = vec![];
    let draft = state
        .trade_draft
        .as_ref()
        .filter(|_| state.center() == Center::TradeDraft);
    if draft.is_none() {
        if items.money > 0 {
            lines.push(Line::note(format!("${}", items.money)));
        }
        if items.jail_cards > 0 {
            lines.push(Line::note(jail_cards(items.jail_cards)));
        }
    }
    let tiles = items.tiles.iter().filter_map(|&tile| game.board.get(tile));
    lines.extend(tiles.map(|tile| {
        let note = if tile.is_mortgaged() {
            " (mortgaged)"
        } else {
            ""
        };
        Line {
            text: format!("{}{note}", short_name(tile)),
            color: Some(tile_color(tile)),
        }
    }));
    if lines.is_empty() {
        lines.push(Line::note(match (draft, side) {
            (None, _) => "nothing".to_owned(),
            (Some(_), Side::Give) => "none of your tiles".to_owned(),
            (Some(draft), Side::Take) => {
                format!("no tiles of {}", player_name(game, draft.partner))
            }
        }));
    }
    let most = if draft.is_some() {
        DRAFT_LINES
    } else {
        OFFER_LINES
    };
    if lines.len() > most {
        let hidden = lines.len() - (most - 1);
        lines.truncate(most - 1);
        lines.push(Line::note(format!("and {hidden} more")));
    }
    lines
}

#[cfg(test)]
mod tests;
