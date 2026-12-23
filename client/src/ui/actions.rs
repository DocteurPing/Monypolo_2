//! What the player can do, and when. The buttons and the keys both use this.
//!
//! The server checks everything again: this only keeps the client from offering
//! what would be refused.

use crate::communication::MessageSender;
use crate::game_state::{Center, GamesState};
use crate::trade_draft::{Side, TradeDraft};
use shared::board::Tile;
use shared::estate;
use shared::protocol::{
    ClientMessage, GameSnapshot, Phase, PlayerSnapshot, Rejection, RoomSnapshot, JAIL_FINE,
    MIN_RAISE, PLAYERS_PER_GAME,
};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    Send(ClientMessage),
    OpenTrade,
    CloseTrade,
    /// Trades with this player instead.
    ChoosePartner(Uuid),
    ChangeMoney(Side, i32),
    ToggleJailCard(Side),
    /// Adds a tile to the trade, or takes it out again.
    ToggleTile(usize),
    /// Turns the sound off, or on again.
    ToggleSound,
}

/// Does something, or asks the server to do it.
pub(crate) fn act(action: Action, state: &mut GamesState, sender: &MessageSender) {
    match action {
        Action::Send(message) => {
            // Keeps impatient players from doing the same thing twice. For these it
            // makes no difference, or the server doesn't answer with a new state.
            state.is_waiting |= !matches!(
                message,
                ClientMessage::Rematch
                    | ClientMessage::StopWaiting
                    | ClientMessage::LeaveGame
                    | ClientMessage::AddComputer
                    | ClientMessage::RemoveComputer { .. }
            );
            sender.send(message);
        }
        Action::OpenTrade => {
            state.selected_tile = None;
            state.trade_draft = next_partner(state, state.id).map(TradeDraft::new);
        }
        Action::CloseTrade => state.trade_draft = None,
        Action::ChoosePartner(partner) => {
            if let Some(draft) = &mut state.trade_draft {
                draft.change_partner(partner);
            }
        }
        Action::ChangeMoney(side, by) => {
            if let (Some(draft), Some(game)) = (&mut state.trade_draft, &state.game) {
                draft.change_money(side, by, game, state.id);
            }
        }
        Action::ToggleJailCard(side) => {
            if let Some(draft) = &mut state.trade_draft {
                let items = draft.items_mut(side);
                items.jail_cards = u8::from(items.jail_cards == 0);
            }
        }
        Action::ToggleTile(position) => {
            if let (Some(draft), Some(game)) = (&mut state.trade_draft, &state.game) {
                // Only offered for tiles that can be traded.
                let _ = draft.toggle_tile(position, game, state.id);
            }
        }
        Action::ToggleSound => state.sounds.toggle(),
    }
}

/// Always possible, on every screen.
pub(crate) fn toggle_sound(_: &GamesState) -> Option<Action> {
    Some(Action::ToggleSound)
}

/// Whether this player is the one who can start the private game.
pub(crate) fn is_host(state: &GamesState, room: &RoomSnapshot) -> bool {
    room.host().is_some_and(|host| host.id == state.id)
}

/// The private game, if this player can decide something about it now.
fn hosted_room(state: &GamesState) -> Option<&RoomSnapshot> {
    let is_ready = !state.is_waiting && !state.is_offline;
    let room = state.room.as_ref().filter(|_| is_ready)?;
    is_host(state, room).then_some(room)
}

/// Starts the private game with everyone who is there.
pub(crate) fn start_room(state: &GamesState) -> Option<Action> {
    let players = hosted_room(state)?.players.len();
    when(
        PLAYERS_PER_GAME.contains(&players),
        ClientMessage::StartRoom,
    )
}

/// Puts a computer player into an empty seat of the private game.
pub(crate) fn add_computer(state: &GamesState) -> Option<Action> {
    let players = hosted_room(state)?.players.len();
    let has_room = players < *PLAYERS_PER_GAME.end();
    when(has_room, ClientMessage::AddComputer)
}

/// Takes the computer player in this seat out of the private game.
pub(crate) fn remove_computer(state: &GamesState, seat: usize) -> Option<Action> {
    let player = hosted_room(state)?.players.get(seat)?;
    let message = ClientMessage::RemoveComputer { player: player.id };
    when(player.is_computer, message)
}

/// The players that this one can trade with, in the order of their seats.
pub(crate) fn partners(game: &GameSnapshot, me: Uuid) -> impl Iterator<Item = &PlayerSnapshot> {
    let players = game.players.iter();
    players.filter(move |player| player.id != me && !player.is_out)
}

/// The first player after this one that it is possible to trade with.
fn next_partner(state: &GamesState, after: Uuid) -> Option<Uuid> {
    let players = &state.game.as_ref()?.players;
    let seat = players.iter().position(|player| player.id == after)?;
    let mut others = (1..=players.len()).map(|step| &players[(seat + step) % players.len()]);
    let partner = others.find(|player| player.id != state.id && !player.is_out);
    partner.map(|player| player.id)
}

/// The game, if this player can do something for their turn in it.
fn my_turn(state: &GamesState, center: Center) -> Option<&GameSnapshot> {
    let game = state.playable()?;
    let is_mine = game.current_player == state.id && state.center() == center;
    is_mine.then_some(game)
}

fn when(is_possible: bool, message: ClientMessage) -> Option<Action> {
    is_possible.then_some(Action::Send(message))
}

pub(crate) fn roll(state: &GamesState) -> Option<Action> {
    let game = my_turn(state, Center::Turn)?;
    when(game.phase == Phase::AwaitingRoll, ClientMessage::Roll)
}

pub(crate) fn buy(state: &GamesState) -> Option<Action> {
    let game = my_turn(state, Center::Turn)?;
    let me = game.player(state.id)?;
    let price = game.board.get(me.position)?.price()?;
    let is_possible = game.phase == Phase::AwaitingBuyDecision && me.money >= price;
    when(is_possible, ClientMessage::Buy)
}

pub(crate) fn decline(state: &GamesState) -> Option<Action> {
    let game = my_turn(state, Center::Turn)?;
    let is_possible = game.phase == Phase::AwaitingBuyDecision;
    when(is_possible, ClientMessage::Decline)
}

pub(crate) fn pay_jail_fine(state: &GamesState) -> Option<Action> {
    roll(state)?;
    let me = state.me()?;
    let is_possible = me.jail_turns > 0 && me.money >= JAIL_FINE;
    when(is_possible, ClientMessage::PayJailFine)
}

pub(crate) fn use_jail_card(state: &GamesState) -> Option<Action> {
    roll(state)?;
    let me = state.me()?;
    let is_possible = me.jail_turns > 0 && me.jail_cards > 0;
    when(is_possible, ClientMessage::UseJailCard)
}

/// Bids this much more than the highest bid.
pub(crate) fn bid(state: &GamesState, raise: u32) -> Option<Action> {
    let (bid, money) = open_auction(state)?;
    let amount = bid + raise;
    when(amount <= money, ClientMessage::Bid { amount })
}

pub(crate) fn lowest_bid(state: &GamesState) -> Option<Action> {
    bid(state, MIN_RAISE)
}

pub(crate) fn pass_auction(state: &GamesState) -> Option<Action> {
    open_auction(state)?;
    when(true, ClientMessage::PassAuction)
}

/// The highest bid, and the money of this player, if they can outbid it.
fn open_auction(state: &GamesState) -> Option<(u32, u32)> {
    let Phase::Auction {
        bid,
        bidder,
        passed,
        ..
    } = &state.playable()?.phase
    else {
        return None;
    };
    let me = state.me()?;
    let is_open = !me.is_out && *bidder != Some(me.id) && !passed.contains(&me.id);
    is_open.then_some((*bid, me.money))
}

/// Something to do with the selected tile, and what it costs or brings.
pub(crate) type TileDeal = (Action, u32);

fn tile_deal(
    state: &GamesState,
    check: fn(&[Tile], usize, Uuid) -> Result<u32, Rejection>,
    is_spending: bool,
    message: fn(usize) -> ClientMessage,
) -> Option<TileDeal> {
    let position = state.selected_tile?;
    let game = my_turn(state, Center::Turn)?;
    let amount = check(&game.board, position, state.id).ok()?;
    let is_owing = matches!(game.phase, Phase::AwaitingPayment { .. });
    if is_spending && (is_owing || amount > state.me()?.money) {
        return None;
    }
    // While pointing at another tile, the card is about that one.
    if state.hovered_tile.is_some_and(|tile| tile != position) {
        return None;
    }
    Some((Action::Send(message(position)), amount))
}

pub(crate) fn build(state: &GamesState) -> Option<TileDeal> {
    let message = |position| ClientMessage::Build { position };
    tile_deal(state, estate::build_cost, true, message)
}

pub(crate) fn sell_house(state: &GamesState) -> Option<TileDeal> {
    let message = |position| ClientMessage::SellHouse { position };
    tile_deal(state, estate::house_value, false, message)
}

pub(crate) fn mortgage(state: &GamesState) -> Option<TileDeal> {
    let message = |position| ClientMessage::Mortgage { position };
    tile_deal(state, estate::mortgage_value, false, message)
}

pub(crate) fn lift_mortgage(state: &GamesState) -> Option<TileDeal> {
    let message = |position| ClientMessage::LiftMortgage { position };
    tile_deal(state, estate::lift_cost, true, message)
}

/// The offer of this player that is waiting for an answer.
fn has_offered(game: &GameSnapshot) -> bool {
    let trade = game.trade.as_ref();
    trade.is_some_and(|trade| trade.from == game.current_player)
}

/// Whether this player has a tile or a jail card that they could give away.
fn has_cards(game: &GameSnapshot, me: Uuid) -> bool {
    let is_tradable = |tile| estate::check_tradable(&game.board, tile, me).is_ok();
    let has_jail_card = game.player(me).is_some_and(|me| me.jail_cards > 0);
    has_jail_card || (0..game.board.len()).any(is_tradable)
}

/// Only with a card to give: money alone doesn't start a trade.
pub(crate) fn open_trade(state: &GamesState) -> Option<Action> {
    let game = my_turn(state, Center::Turn)?;
    let is_possible = game.trades_left > 0 && !has_offered(game) && has_cards(game, state.id);
    is_possible.then_some(Action::OpenTrade)
}

pub(crate) fn withdraw_trade(state: &GamesState) -> Option<Action> {
    let game = my_turn(state, Center::Turn)?;
    when(has_offered(game), ClientMessage::WithdrawTrade)
}

pub(crate) fn close_trade(state: &GamesState) -> Option<Action> {
    my_turn(state, Center::TradeDraft)?;
    Some(Action::CloseTrade)
}

/// Trades with the player in this seat instead. Only when there is a choice.
pub(crate) fn choose_partner(state: &GamesState, seat: usize) -> Option<Action> {
    let game = my_turn(state, Center::TradeDraft)?;
    let player = game.players.get(seat)?;
    let is_partner = partners(game, state.id).any(|partner| partner.id == player.id);
    let has_choice = partners(game, state.id).nth(1).is_some();
    (is_partner && has_choice).then_some(Action::ChoosePartner(player.id))
}

/// Puts the jail card of the giver into the trade, if they have one.
pub(crate) fn add_jail_card(state: &GamesState, side: Side) -> Option<Action> {
    let game = my_turn(state, Center::TradeDraft)?;
    let draft = state.trade_draft.as_ref()?;
    let has_card = game.player(draft.giver(side, state.id))?.jail_cards > 0;
    let is_in = draft.items(side).jail_cards > 0;
    (has_card && !is_in).then_some(Action::ToggleJailCard(side))
}

pub(crate) fn offer_trade(state: &GamesState) -> Option<Action> {
    let game = my_turn(state, Center::TradeDraft)?;
    let draft = state.trade_draft.as_ref()?;
    let message = ClientMessage::OfferTrade {
        to: draft.partner,
        give: draft.give.clone(),
        take: draft.take.clone(),
    };
    let is_complete = !draft.give.is_empty() && !draft.take.is_empty();
    when(game.trades_left > 0 && is_complete, message)
}

pub(crate) fn answer_trade(state: &GamesState, accept: bool) -> Option<Action> {
    let id = state.playable()?.trade.as_ref()?.id;
    let is_asked = state.center() == Center::TradeOffer;
    when(is_asked, ClientMessage::AnswerTrade { id, accept })
}

#[cfg(test)]
mod tests;
