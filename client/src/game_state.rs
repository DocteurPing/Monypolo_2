use crate::communication::{Login, NetworkEvent};
use crate::descriptions::{describe_event, describe_rejection};
use crate::screens::board::{
    spawn_board_root, spawn_owner_marker, spawn_tiles, spawn_token, token_spots, OwnerMark,
    TilePulse, TokenMove,
};
use crate::screens::GameStateEnum;
use crate::trade_draft::{Side, TradeDraft};
use crate::ui::board_tile::TileEntity;
use crate::ui::event_log::LOG_LINES;
use crate::ui::sounds::{sound_of, Sound, Sounds};
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use shared::estate;
use shared::protocol::{
    CardDeck, GameEvent, GameSnapshot, Phase, PlayerSnapshot, Rejection, RoomSnapshot,
    ServerMessage,
};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use uuid::Uuid;

const TOAST_SECONDS: f32 = 3.0;
/// Messages take a moment, so the time that is left never matches exactly.
const CLOCK_TOLERANCE: Duration = Duration::from_millis(500);

/// What the middle of the board is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Center {
    Turn,
    Auction,
    /// Someone offered this player a trade.
    TradeOffer,
    /// This player is putting a trade together.
    TradeDraft,
    Over,
}

/// The Chance or Community Chest card that was drawn last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DrawnCard {
    pub(crate) player: String,
    pub(crate) deck: CardDeck,
    pub(crate) text: String,
}

/// Everything the client knows. It only repeats what the server says: the
/// rules are never applied here.
#[derive(Resource, Debug, Default)]
pub(crate) struct GamesState {
    /// Nil until the server has welcomed this client.
    pub(crate) id: Uuid,
    pub(crate) local_name: String,
    /// The address of the server that the player chose.
    pub(crate) server: String,
    /// This server has neither welcomed the player nor failed to answer yet.
    pub(crate) is_connecting: bool,
    pub(crate) is_offline: bool,
    /// Why the player can't use the address that they typed, or can't play on
    /// that server.
    pub(crate) login_problem: Option<String>,
    /// The player is in the menu to change their name or the server. Until they
    /// have done so, they stay on the one that they are on.
    pub(crate) is_changing_login: bool,
    /// How many players are waiting, and how many are needed.
    pub(crate) queue: Option<(usize, usize)>,
    /// The private game that this player waits in.
    pub(crate) room: Option<RoomSnapshot>,
    /// The code of the private game that the player was in when the connection
    /// was lost, to get back there.
    pub(crate) lost_code: Option<String>,
    /// Why the code that the player typed didn't work.
    pub(crate) code_problem: Option<String>,
    pub(crate) game: Option<GameSnapshot>,
    pub(crate) turn_ends_at: Option<Instant>,
    /// How much time there was when the clock was last wound up.
    pub(crate) turn_length: Duration,
    pub(crate) last_dice: Option<(u8, u8)>,
    /// How often the dice were rolled, to notice the same roll twice.
    pub(crate) rolls: usize,
    /// Who rolled [`GamesState::last_dice`].
    pub(crate) last_roller: Option<Uuid>,
    /// The current player rolled a double, and goes again.
    pub(crate) rolls_again: bool,
    /// What happened lately, oldest first.
    pub(crate) log: VecDeque<(String, ToastKind)>,
    pub(crate) sounds: Sounds,
    /// How many players want a rematch, out of those still here.
    pub(crate) rematch: Option<(usize, usize)>,
    /// This player did something, but the server has not answered yet.
    pub(crate) is_waiting: bool,
    /// Until the next roll.
    pub(crate) drawn_card: Option<DrawnCard>,
    /// The tile under the mouse.
    pub(crate) hovered_tile: Option<usize>,
    /// The tile that was clicked, to do something with it.
    pub(crate) selected_tile: Option<usize>,
    pub(crate) trade_draft: Option<TradeDraft>,
    entities: GameEntities,
}

/// The board on screen for the current game.
#[derive(Debug, Default)]
struct GameEntities {
    /// Everything else is a child of this one.
    root: Option<Entity>,
    /// In board order.
    tiles: Vec<TileEntity>,
    /// In the order of the players.
    tokens: Vec<Entity>,
    /// In board order: what the marker of the owner shows, and the marker.
    owner_markers: Vec<Option<(OwnerMark, Entity)>>,
}

impl GamesState {
    /// What the game starts with.
    pub(crate) fn before_login(login: Login, is_connecting: bool) -> Self {
        GamesState {
            local_name: login.name,
            server: login.address,
            is_connecting,
            ..default()
        }
    }

    pub(crate) fn me(&self) -> Option<&PlayerSnapshot> {
        self.game.as_ref()?.player(self.id)
    }

    /// The game, unless it has to wait for the server first.
    pub(crate) fn playable(&self) -> Option<&GameSnapshot> {
        let is_ready = !self.is_waiting && !self.is_offline;
        self.game.as_ref().filter(|_| is_ready)
    }

    pub(crate) fn center(&self) -> Center {
        let Some(game) = &self.game else {
            return Center::Turn;
        };
        let trade = game.trade.as_ref();
        match game.phase {
            Phase::Over { .. } => Center::Over,
            Phase::Auction { .. } => Center::Auction,
            _ if trade.is_some_and(|trade| trade.to == self.id) => Center::TradeOffer,
            _ if self.trade_draft.is_some() => Center::TradeDraft,
            _ => Center::Turn,
        }
    }

    /// The tile that the details are about: the one under the mouse, the one
    /// that was clicked, or the one the current player stands on.
    pub(crate) fn shown_tile(&self) -> Option<usize> {
        let game = self.game.as_ref()?;
        let standing_on = || Some(game.player(game.current_player)?.position);
        (self.hovered_tile.or(self.selected_tile)).or_else(standing_on)
    }

    /// Whether a tile can't be part of the trade that is being put together.
    /// The others stand out, to show what can be clicked.
    pub(crate) fn is_out_of_trade(&self, position: usize) -> bool {
        let (Center::TradeDraft, Some(draft), Some(game)) =
            (self.center(), &self.trade_draft, &self.game)
        else {
            return false;
        };
        let can_give = |player| estate::check_tradable(&game.board, position, player).is_ok();
        !can_give(self.id) && !can_give(draft.partner)
    }

    /// Whether a tile stands out on the board.
    pub(crate) fn is_highlighted(&self, position: usize) -> bool {
        let trade = self.game.as_ref().and_then(|game| game.trade.as_ref());
        let has = |tiles: &[usize]| tiles.contains(&position);
        match (self.center(), &self.trade_draft, trade) {
            (Center::TradeDraft, Some(draft), _) => [Side::Give, Side::Take]
                .iter()
                .any(|&side| has(&draft.items(side).tiles)),
            (Center::TradeOffer, _, Some(trade)) => {
                has(&trade.give.tiles) || has(&trade.take.tiles)
            }
            _ => self.selected_tile == Some(position),
        }
    }

    pub(crate) fn winner(&self) -> Option<Uuid> {
        match self.game.as_ref()?.phase {
            Phase::Over { winner } => Some(winner),
            _ => None,
        }
    }

    /// Whether everyone else has left a finished game.
    pub(crate) fn is_alone(&self) -> bool {
        self.rematch.is_some_and(|(_, players)| players < 2)
    }

    pub(crate) fn time_left(&self, now: Instant) -> Duration {
        self.turn_ends_at
            .map_or(Duration::ZERO, |end| end.saturating_duration_since(now))
    }

    fn log(&mut self, text: String, kind: ToastKind) {
        self.log.push_back((text, kind));
        if self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }
}

/// What it takes to change what is on screen.
#[derive(SystemParam)]
pub(crate) struct GameUi<'w, 's> {
    pub(crate) commands: Commands<'w, 's>,
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
    pub(crate) materials: ResMut<'w, Assets<ColorMaterial>>,
    toast_count: ResMut<'w, ToastCount>,
    screen: Res<'w, State<GameStateEnum>>,
    next_screen: ResMut<'w, NextState<GameStateEnum>>,
}

impl GameUi<'_, '_> {
    fn go_to(&mut self, screen: GameStateEnum) {
        // Going to the current screen again would set it up twice.
        NextState::set_if_neq(&mut self.next_screen, screen);
    }

    fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        let (commands, count) = (&mut self.commands, &mut self.toast_count);
        spawn_toast(commands, text.into(), kind, TOAST_SECONDS, count);
    }
}

pub(crate) fn handle_network_event(event: NetworkEvent, state: &mut GamesState, ui: &mut GameUi) {
    match event {
        NetworkEvent::Connected => {
            if state.is_offline {
                ui.toast("Connected to the server", ToastKind::Success);
            }
            state.is_offline = false;
            state.is_connecting = false;
        }
        NetworkEvent::Disconnected => {
            // The menu says it itself if there never was a connection.
            if !state.is_offline && !state.is_connecting {
                ui.toast(
                    "No connection to the server, retrying...",
                    ToastKind::Danger,
                );
            }
            state.is_offline = true;
            state.is_connecting = false;
            state.is_waiting = false;
        }
        NetworkEvent::Refused(reason) => {
            log::warn!("The server refused the player: {reason:?}");
            back_to_menu(state, ui);
            // There, they can try again with another name or server.
            state.id = Uuid::nil();
            state.is_offline = false;
            state.is_connecting = false;
            state.login_problem = Some(describe_rejection(reason));
        }
        NetworkEvent::Received(message) => handle_message(*message, state, ui),
    }
}

fn handle_message(message: ServerMessage, state: &mut GamesState, ui: &mut GameUi) {
    match message {
        ServerMessage::Welcome { player, .. } => {
            // A different id means that the server could not put us back where
            // we were before the connection was lost.
            if !state.id.is_nil() && state.id != player {
                let lost_code = state.room.take().map(|room| room.code);
                back_to_menu(state, ui);
                state.lost_code = lost_code;
            }
            state.id = player;
        }
        ServerMessage::QueueStatus { waiting, players } => {
            state.queue = Some((waiting, players));
        }
        ServerMessage::RoomStatus { room } => {
            state.room = Some(room);
            state.code_problem = None;
            state.is_waiting = false;
            ui.go_to(GameStateEnum::Game);
        }
        ServerMessage::WaitingStopped | ServerMessage::GameLeft => back_to_menu(state, ui),
        ServerMessage::GameJoined { state: game } => {
            // Whoever waits for a new game is on the game screen, with no game
            // yet. Others come back to one, where nothing has just happened.
            let was_waiting = *ui.screen.get() == GameStateEnum::Game && state.game.is_none();
            let is_new = was_waiting || state.winner().is_some();
            clear_game(state, ui);
            if is_new && game.current_player == state.id {
                state.sounds.add(Sound::MyTurn);
            }
            if let Some(me) = game.player(state.id) {
                // A player who comes back still has the name from before.
                state.local_name.clone_from(&me.name);
            }
            ui.go_to(GameStateEnum::Game);
            spawn_game(&game, &mut state.entities, ui);
            show_game(game, state, ui);
        }
        ServerMessage::GameUpdated {
            events,
            state: game,
        } => {
            for event in &events {
                match event {
                    GameEvent::DiceRolled { dice, player } => {
                        state.last_dice = Some(*dice);
                        state.last_roller = Some(*player);
                        state.rolls += 1;
                        state.drawn_card = None;
                    }
                    // The same player again means that they rolled a double.
                    GameEvent::TurnStarted { player } => {
                        let was_double = state.last_dice.is_some_and(|(a, b)| a == b);
                        state.rolls_again = was_double && state.last_roller == Some(*player);
                    }
                    GameEvent::CardDrawn { player, deck, text } => {
                        state.drawn_card = Some(DrawnCard {
                            player: player_name(&game, *player).to_owned(),
                            deck: *deck,
                            text: text.clone(),
                        });
                    }
                    _ => {}
                }
                if let Some((text, kind)) = describe_event(event, &game) {
                    state.log(text, kind);
                }
                if let Some(sound) = sound_of(event, state) {
                    state.sounds.add(sound);
                }
            }
            if state.game.is_some() {
                show_game(game, state, ui);
            }
        }
        ServerMessage::RematchStatus { ready, players } => {
            state.rematch = Some((ready, players));
        }
        ServerMessage::Rejected { reason } => {
            log::warn!("The server rejected a message: {reason:?}");
            state.is_waiting = false;
            let text = describe_rejection(reason);
            match reason {
                // These are shown next to the code that was typed.
                Rejection::NoSuchRoom | Rejection::RoomFull | Rejection::RoomStarted
                    if state.room.is_none() =>
                {
                    state.code_problem = Some(text);
                }
                _ => ui.toast(text, ToastKind::Warning),
            }
        }
    }
}

fn back_to_menu(state: &mut GamesState, ui: &mut GameUi) {
    clear_game(state, ui);
    ui.go_to(GameStateEnum::Menu);
}

/// Forgets the current game, and removes it from the screen.
fn clear_game(state: &mut GamesState, ui: &mut GameUi) {
    if let Some(root) = state.entities.root {
        ui.commands.entity(root).despawn();
    }
    *state = GamesState {
        id: state.id,
        local_name: std::mem::take(&mut state.local_name),
        server: std::mem::take(&mut state.server),
        is_connecting: state.is_connecting,
        is_offline: state.is_offline,
        is_changing_login: state.is_changing_login,
        sounds: state.sounds.emptied(),
        ..default()
    };
}

/// Spawns everything that stays on the board for the whole game.
fn spawn_game(game: &GameSnapshot, entities: &mut GameEntities, ui: &mut GameUi) {
    let root = spawn_board_root(ui);
    entities.root = Some(root);
    entities.tiles = spawn_tiles(root, &game.board, ui);
    entities.owner_markers = vec![None; game.board.len()];
    let spots = token_spots(&game.players);
    entities.tokens = (game.players.iter().zip(spots).enumerate())
        .map(|(seat, (player, spot))| spawn_token(root, seat, player, spot, ui))
        .collect();
}

/// Updates the screen to a new state of the game.
fn show_game(game: GameSnapshot, state: &mut GamesState, ui: &mut GameUi) {
    if let Some(old) = &state.game {
        move_tokens(old, &game, &state.entities, ui);
    }
    update_owner_markers(&game, &mut state.entities, ui);
    update_plans(&game, state);

    let time_left = Duration::from_millis(game.time_left_ms);
    let now = Instant::now();
    if time_left > state.time_left(now) + CLOCK_TOLERANCE {
        state.turn_length = time_left;
    }
    state.turn_ends_at = Some(now + time_left);
    state.is_waiting = false;
    state.game = Some(game);
}

/// Drops what the player was about to do, if it makes no sense any more.
fn update_plans(game: &GameSnapshot, state: &mut GamesState) {
    let is_asked_about_tile = matches!(
        game.phase,
        Phase::AwaitingBuyDecision | Phase::Auction { .. }
    );
    let is_new = (state.game.as_ref()).is_none_or(|old| {
        std::mem::discriminant(&old.phase) != std::mem::discriminant(&game.phase)
    });
    if is_asked_about_tile && is_new {
        // The details should be about that tile.
        state.selected_tile = None;
    }

    let me = state.id;
    let can_trade = game.current_player == me
        && !matches!(game.phase, Phase::Auction { .. } | Phase::Over { .. });
    state.trade_draft = state.trade_draft.take().filter(|draft| {
        let is_here = game.player(draft.partner).is_some_and(|p| !p.is_out);
        let is_offered = game.trade.as_ref().is_some_and(|trade| {
            trade.from == me
                && (trade.to, &trade.give, &trade.take) == (draft.partner, &draft.give, &draft.take)
        });
        can_trade && is_here && !is_offered
    });
    if let Some(draft) = &mut state.trade_draft {
        draft.update(game, me);
    }
}

fn move_tokens(old: &GameSnapshot, game: &GameSnapshot, entities: &GameEntities, ui: &mut GameUi) {
    let old_spots = token_spots(&old.players);
    let spots = token_spots(&game.players);
    for (seat, (before, now)) in old.players.iter().zip(&game.players).enumerate() {
        let token_move = if before.position != now.position {
            let token_move = TokenMove::between(before.position, now.position, spots[seat]);
            if let Some(tile) = entities.tiles.get(now.position) {
                let pulse = TilePulse::after(token_move.duration());
                ui.commands.entity(tile.root).insert(pulse);
            }
            token_move
        } else if old_spots[seat] != spots[seat] {
            TokenMove::within_tile(spots[seat])
        } else {
            continue;
        };
        ui.commands.entity(entities.tokens[seat]).insert(token_move);
    }
}

fn update_owner_markers(game: &GameSnapshot, entities: &mut GameEntities, ui: &mut GameUi) {
    let tiles = entities.tiles.iter().zip(&mut entities.owner_markers);
    for ((tile_entity, marker), tile) in tiles.zip(&game.board) {
        let seat = (game.players.iter()).position(|player| Some(player.id) == tile.owner());
        let mark = seat.map(|seat| OwnerMark {
            seat,
            houses: tile.houses(),
            is_mortgaged: tile.is_mortgaged(),
        });
        if marker.map(|(shown, _)| shown) == mark {
            continue;
        }
        if let Some((_, entity)) = marker.take() {
            ui.commands.entity(entity).despawn();
        }
        *marker = mark.map(|mark| {
            let owner = &game.players[mark.seat];
            let entity = spawn_owner_marker(tile_entity.root, mark, owner, ui);
            (mark, entity)
        });
        if let Some(price) = tile_entity.price {
            let visibility = if marker.is_some() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            ui.commands.entity(price).insert(visibility);
        }
    }
}

pub(crate) fn player_name(game: &GameSnapshot, player: Uuid) -> &str {
    game.player(player)
        .map_or("Someone", |player| player.name.as_str())
}

#[cfg(test)]
mod tests;
