use crate::communication::NetworkEvent;
use crate::screens::board::{
    spawn_board, spawn_owner_marker, spawn_token, token_position, TilePulse, TokenMove,
};
use crate::screens::GameStateEnum;
use crate::ui::buttons::{spawn_buy_prompt, spawn_game_over_panel};
use crate::ui::scoreboard::spawn_player_panel;
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use shared::board::Tile;
use shared::protocol::{GameEvent, GameSnapshot, Phase, Rejection, ServerMessage, MAX_NAME_LENGTH};
use std::time::{Duration, Instant};
use uuid::Uuid;

const TOAST_SECONDS: f32 = 2.0;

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
    pub(crate) last_dice: Option<(u8, u8)>,
    /// How many players want a rematch, out of those still here.
    pub(crate) rematch: Option<(usize, usize)>,
    /// The dice were rolled, but the server has not answered yet.
    pub(crate) is_rolling: bool,
    pub(crate) entities: GameEntities,
}

/// What is on screen for the current game.
#[derive(Debug, Default)]
pub(crate) struct GameEntities {
    /// In board order.
    pub(crate) tiles: Vec<Entity>,
    /// In the order of the players.
    tokens: Vec<Entity>,
    /// In board order: the owner being shown, and their marker.
    owner_markers: Vec<Option<(Uuid, Entity)>>,
    scoreboard: Option<Entity>,
    pub(crate) buy_prompt: Option<Entity>,
    game_over_panel: Option<Entity>,
}

impl GamesState {
    pub(crate) fn can_roll(&self) -> bool {
        !self.is_rolling && !self.is_offline && self.is_my_turn_to(Phase::AwaitingRoll)
    }

    fn is_my_turn_to(&self, phase: Phase) -> bool {
        self.game
            .as_ref()
            .is_some_and(|game| game.phase == phase && game.current_player == self.id)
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
            state.is_rolling = false;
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
                }
                if let Some((text, kind)) = describe_event(event, &game) {
                    ui.toast(text, kind);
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
            state.is_rolling = false;
            ui.toast(describe_rejection(reason), ToastKind::Warning);
            update_prompts(state, ui);
        }
    }
}

fn back_to_menu(state: &mut GamesState, ui: &mut GameUi) {
    clear_game(state, ui);
    ui.go_to(GameStateEnum::Menu);
}

/// Forgets the current game, and removes it from the screen.
fn clear_game(state: &mut GamesState, ui: &mut GameUi) {
    let entities = std::mem::take(&mut state.entities);
    // Owner markers are children of their tile and go with it.
    let on_screen = (entities.tiles.into_iter())
        .chain(entities.tokens)
        .chain(entities.scoreboard)
        .chain(entities.buy_prompt)
        .chain(entities.game_over_panel);
    for entity in on_screen {
        ui.commands.entity(entity).despawn();
    }
    *state = GamesState {
        id: state.id,
        local_name: std::mem::take(&mut state.local_name),
        is_offline: state.is_offline,
        ..default()
    };
}

/// Spawns everything that stays on screen for the whole game.
fn spawn_game(game: &GameSnapshot, entities: &mut GameEntities, ui: &mut GameUi) {
    entities.tiles = spawn_board(&game.board, ui);
    entities.owner_markers = vec![None; game.board.len()];
    entities.tokens = (game.players.iter().enumerate())
        .map(|(seat, player)| spawn_token(seat, player, ui))
        .collect();
    entities.scoreboard = Some(spawn_player_panel(&mut ui.commands, &game.players));
}

/// Updates the screen to a new state of the game.
fn show_game(game: GameSnapshot, state: &mut GamesState, ui: &mut GameUi) {
    if let Some(old) = &state.game {
        for (seat, (before, now)) in old.players.iter().zip(&game.players).enumerate() {
            if before.position != now.position {
                let token_move = TokenMove::to(token_position(seat, now.position));
                ui.commands
                    .entity(state.entities.tokens[seat])
                    .insert(token_move);
                if let Some(&tile) = state.entities.tiles.get(now.position) {
                    ui.commands.entity(tile).insert(TilePulse::new());
                }
            }
        }
    }
    update_owner_markers(&game, &mut state.entities, ui);

    state.turn_ends_at = Some(Instant::now() + Duration::from_millis(game.time_left_ms));
    state.is_rolling = false;
    state.game = Some(game);
    update_prompts(state, ui);
}

fn update_owner_markers(game: &GameSnapshot, entities: &mut GameEntities, ui: &mut GameUi) {
    let tiles = entities.tiles.iter().zip(&mut entities.owner_markers);
    for ((&tile_entity, marker), tile) in tiles.zip(&game.board) {
        let owner = tile.owner();
        if marker.map(|(shown, _)| shown) == owner {
            continue;
        }
        if let Some((_, entity)) = marker.take() {
            ui.commands.entity(entity).despawn();
        }
        let seat = game.players.iter().position(|p| Some(p.id) == owner);
        if let (Some(owner), Some(seat)) = (owner, seat) {
            *marker = Some((owner, spawn_owner_marker(tile_entity, seat, ui)));
        }
    }
}

/// Shows or hides the buy prompt and the game over panel.
fn update_prompts(state: &mut GamesState, ui: &mut GameUi) {
    let must_decide = state.is_my_turn_to(Phase::AwaitingBuyDecision);
    let Some(game) = &state.game else {
        return;
    };
    match state.entities.buy_prompt {
        None if must_decide => {
            let tile = (game.player(state.id)).and_then(|player| game.board.get(player.position));
            state.entities.buy_prompt = tile.map(|tile| {
                let price = tile.price().unwrap_or_default();
                spawn_buy_prompt(&mut ui.commands, tile_name(tile), price)
            });
        }
        Some(prompt) if !must_decide => {
            ui.commands.entity(prompt).despawn();
            state.entities.buy_prompt = None;
        }
        _ => {}
    }
    if let (Phase::Over { winner }, None) = (game.phase, state.entities.game_over_panel) {
        let title = format!("{} wins!", player_name(game, winner));
        state.entities.game_over_panel = Some(spawn_game_over_panel(&mut ui.commands, title));
    }
}

fn player_name(game: &GameSnapshot, player: Uuid) -> &str {
    game.player(player)
        .map_or("Someone", |player| player.name.as_str())
}

fn tile_name(tile: &Tile) -> &str {
    match tile {
        Tile::Property { name, .. } => name,
        Tile::Railroad { .. } => "Railroad",
        Tile::Utility { .. } => "Utility",
        _ => "this tile",
    }
}

/// The toast for an event, or `None` if the screen already shows it.
fn describe_event(event: &GameEvent, game: &GameSnapshot) -> Option<(String, ToastKind)> {
    let name = |player: &Uuid| player_name(game, *player);
    let tile = |position: &usize| game.board.get(*position).map_or("this tile", tile_name);
    Some(match event {
        GameEvent::Moved { .. } | GameEvent::BuyOffered { .. } | GameEvent::GameOver { .. } => {
            return None
        }
        GameEvent::TurnStarted { player } => (format!("{}'s turn!", name(player)), ToastKind::Info),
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
