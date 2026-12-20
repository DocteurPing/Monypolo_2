use crate::communication::NetworkEvent;
use crate::screens::board::{
    spawn_board_root, spawn_owner_marker, spawn_tiles, spawn_token, token_spots, TilePulse,
    TokenMove,
};
use crate::screens::GameStateEnum;
use crate::ui::board_tile::{tile_name, TileEntity};
use crate::ui::event_log::LOG_LINES;
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use shared::protocol::{GameEvent, GameSnapshot, Phase, Rejection, ServerMessage, MAX_NAME_LENGTH};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use uuid::Uuid;

const TOAST_SECONDS: f32 = 3.0;

/// Everything the client knows. It only repeats what the server says: the
/// rules are never applied here.
#[derive(Resource, Debug, Default)]
pub(crate) struct GamesState {
    /// Nil until the server has welcomed this client.
    pub(crate) id: Uuid,
    pub(crate) local_name: String,
    pub(crate) is_offline: bool,
    /// How many players are waiting, and how many are needed.
    pub(crate) queue: Option<(usize, usize)>,
    pub(crate) game: Option<GameSnapshot>,
    pub(crate) turn_ends_at: Option<Instant>,
    /// The most time that was left so far.
    pub(crate) turn_length: Duration,
    pub(crate) last_dice: Option<(u8, u8)>,
    /// How often the dice were rolled, to notice the same roll twice.
    pub(crate) rolls: usize,
    /// What happened lately, oldest first.
    pub(crate) log: VecDeque<(String, ToastKind)>,
    /// How many players want a rematch, out of those still here.
    pub(crate) rematch: Option<(usize, usize)>,
    /// This player did something, but the server has not answered yet.
    pub(crate) is_waiting: bool,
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
    /// In board order: the owner being shown, and their marker.
    owner_markers: Vec<Option<(Uuid, Entity)>>,
}

impl GamesState {
    pub(crate) fn can_roll(&self) -> bool {
        self.can_act_in(Phase::AwaitingRoll)
    }

    /// Whether the player can buy or decline the tile they are on.
    pub(crate) fn can_decide(&self) -> bool {
        self.can_act_in(Phase::AwaitingBuyDecision)
    }

    fn can_act_in(&self, phase: Phase) -> bool {
        let is_my_turn =
            |game: &GameSnapshot| game.phase == phase && game.current_player == self.id;
        !self.is_waiting && !self.is_offline && self.game.as_ref().is_some_and(is_my_turn)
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
        }
        NetworkEvent::Disconnected => {
            if !state.is_offline {
                ui.toast(
                    "No connection to the server, retrying...",
                    ToastKind::Danger,
                );
            }
            state.is_offline = true;
            state.is_waiting = false;
        }
        NetworkEvent::Received(message) => handle_message(message, state, ui),
    }
}

fn handle_message(message: ServerMessage, state: &mut GamesState, ui: &mut GameUi) {
    match message {
        ServerMessage::Welcome { player, .. } => {
            // A different id means that the server could not put us back where
            // we were before the connection was lost.
            if !state.id.is_nil() && state.id != player {
                back_to_menu(state, ui);
            }
            state.id = player;
        }
        ServerMessage::QueueStatus { waiting, players } => {
            state.queue = Some((waiting, players));
        }
        ServerMessage::QueueLeft | ServerMessage::GameLeft => back_to_menu(state, ui),
        ServerMessage::GameJoined { state: game } => {
            clear_game(state, ui);
            ui.go_to(GameStateEnum::Game);
            spawn_game(&game, &mut state.entities, ui);
            show_game(game, state, ui);
        }
        ServerMessage::GameUpdated {
            events,
            state: game,
        } => {
            for event in &events {
                if let GameEvent::DiceRolled { dice, .. } = event {
                    state.last_dice = Some(*dice);
                    state.rolls += 1;
                }
                if let Some((text, kind)) = describe_event(event, &game) {
                    state.log(text, kind);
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
            ui.toast(describe_rejection(reason), ToastKind::Warning);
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
        is_offline: state.is_offline,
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

    let time_left = Duration::from_millis(game.time_left_ms);
    state.turn_ends_at = Some(Instant::now() + time_left);
    state.turn_length = state.turn_length.max(time_left);
    state.is_waiting = false;
    state.game = Some(game);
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
        let owner = tile.owner();
        if marker.map(|(shown, _)| shown) == owner {
            continue;
        }
        if let Some((_, entity)) = marker.take() {
            ui.commands.entity(entity).despawn();
        }
        let seat = game.players.iter().position(|p| Some(p.id) == owner);
        *marker = seat.map(|seat| {
            let owner = &game.players[seat];
            let entity = spawn_owner_marker(tile_entity.root, seat, owner, ui);
            (owner.id, entity)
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

fn player_name(game: &GameSnapshot, player: Uuid) -> &str {
    game.player(player)
        .map_or("Someone", |player| player.name.as_str())
}

/// The line in the log for an event, or `None` if the screen already shows it.
fn describe_event(event: &GameEvent, game: &GameSnapshot) -> Option<(String, ToastKind)> {
    let name = |player: &Uuid| player_name(game, *player);
    let tile = |position: &usize| game.board.get(*position).map_or("this tile", tile_name);
    Some(match event {
        GameEvent::TurnStarted { .. }
        | GameEvent::Moved { .. }
        | GameEvent::BuyOffered { .. }
        | GameEvent::GameOver { .. } => return None,
        GameEvent::TurnTimedOut { player } => (
            format!("{} took too long", name(player)),
            ToastKind::Warning,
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

fn describe_rejection(reason: Rejection) -> String {
    let text = match reason {
        Rejection::IncompatibleVersion => "This version of the game doesn't match the server's",
        Rejection::InvalidName => {
            return format!("Please enter a name of 1 to {MAX_NAME_LENGTH} characters")
        }
        Rejection::AlreadyInQueue => "You are already waiting for a game",
        Rejection::AlreadyInGame => "You are already in a game",
        Rejection::NotInGame => "You are not in a game any more",
        Rejection::NotYourTurn => "It is not your turn",
        Rejection::NotNow => "You can't do that right now",
        Rejection::CannotAfford => "You can't afford this",
        Rejection::GameOver => "The game is over",
        // These can only come from a bug in the client.
        Rejection::Malformed
        | Rejection::HelloExpected
        | Rejection::AlreadyIdentified
        | Rejection::InvalidPlayerCount => "The server did not understand that",
    };
    text.to_owned()
}

#[cfg(test)]
mod tests;
