use crate::communication::{receive_messages, Login, MessageSender, NetworkReceiver};
use crate::game_state::GamesState;
use crate::screens::GameStateEnum;
use crate::tools::despawn_screen;
use crate::ui::buttons::{action_button_system, spawn_button, ButtonKind};
use crate::ui::live::{LiveText, LiveTextColor, ShownWhen};
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use crate::ui::{fonts, sounds, theme};
use bevy::{app::AppExit, prelude::*};
use bevy_simple_text_input::{
    TextInput, TextInputCursorPos, TextInputInactive, TextInputPlaceholder, TextInputPlugin,
    TextInputSettings, TextInputSubmitMessage, TextInputSystem, TextInputTextColor,
    TextInputTextFont, TextInputValue,
};
use shared::protocol::{
    clean_address, clean_code, clean_name, ClientMessage, DEFAULT_ADDRESS, MAX_NAME_LENGTH,
    PLAYERS_PER_GAME, ROOM_CODE_LENGTH,
};
use uuid::Uuid;

const CONTENT_WIDTH: f32 = 280.0;
const BUTTON_SIZE: Vec2 = Vec2::new(CONTENT_WIDTH, 52.0);
const CODE_BUTTON_SIZE: Vec2 = Vec2::new(88.0, 48.0);
const CHANGE_BUTTON_SIZE: Vec2 = Vec2::new(72.0, 32.0);

/// More than the longest name that a computer can have, and its port.
const MAX_ADDRESS_LENGTH: usize = 260;
/// For what is less important than the rest.
const SMALL_FONT_SIZE: f32 = 13.0;

pub(crate) fn menu_plugin(app: &mut App) {
    app.add_plugins(TextInputPlugin)
        .insert_resource(PlayerCount(*PLAYERS_PER_GAME.start()))
        .insert_resource(LoginFocus(MenuInput::Name))
        .add_systems(OnEnter(GameStateEnum::Menu), menu_setup)
        .add_systems(
            OnExit(GameStateEnum::Menu),
            despawn_screen::<OnMainMenuScreen>,
        )
        .add_systems(
            Update,
            (
                // After the messages, which may already lead to the next screen.
                (menu_action, update_player_count)
                    .chain()
                    .after(receive_messages),
                (move_login_focus, choose_input)
                    .chain()
                    .before(TextInputSystem),
                capitalize_code,
                action_button_system,
            )
                .run_if(in_state(GameStateEnum::Menu)),
        );
}

// Tag component used to tag entities added on the main menu screen
#[derive(Component)]
struct OnMainMenuScreen;

/// How many players to play with.
#[derive(Resource, PartialEq, Debug)]
pub(crate) struct PlayerCount(pub(crate) usize);

/// What the player types into a field.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum MenuInput {
    Name,
    /// The address of the server.
    Address,
    /// The code of a private game.
    Code,
}

/// Which of the two fields of the login the player types into.
#[derive(Resource)]
struct LoginFocus(MenuInput);

// All actions that can be triggered from a button click
#[derive(Component, Clone, Copy)]
pub(crate) enum MenuButtonAction {
    /// Goes to the server with the address and the name that were typed.
    LogIn,
    /// Shows the fields for these again.
    ChangeLogin,
    SetPlayerCount(usize),
    Join,
    /// Joins the private game with the code that was typed.
    JoinRoom,
    CreateRoom,
    Quit,
}

/// Whether a server has welcomed the player, and they don't want to change it.
fn is_logged_in(state: &GamesState) -> bool {
    !state.id.is_nil() && !state.is_changing_login
}

fn column(row_gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(row_gap),
        ..default()
    }
}

fn menu_setup(mut commands: Commands, state: Res<GamesState>, players: Res<PlayerCount>) {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(theme::COLOR_BACKGROUND),
            OnMainMenuScreen,
        ))
        .with_children(|screen| {
            // There is no key for it here, where keys type into the fields.
            screen
                .spawn(theme::corner())
                .with_children(|corner| sounds::spawn_mute_button(corner, ""));
            screen
                .spawn((
                    Node {
                        padding: UiRect::all(Val::Px(theme::SPACING_XL)),
                        border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                        border_radius: theme::panel_radius(),
                        ..column(theme::SPACING_MD)
                    },
                    theme::panel_style(),
                ))
                .with_children(|panel| {
                    theme::spawn_wordmark(panel, 48.0);
                    panel
                        .spawn((
                            column(theme::SPACING_SM),
                            ShownWhen::new(|state| !is_logged_in(state)),
                        ))
                        .with_children(|section| spawn_login(section, &state));
                    panel
                        .spawn((column(theme::SPACING_SM), ShownWhen::new(is_logged_in)))
                        .with_children(|section| {
                            spawn_profile(section);
                            spawn_game_choice(section, players.0);
                            spawn_private_choice(section, state.lost_code.as_deref());
                        });
                    let quit = MenuButtonAction::Quit;
                    spawn_button(panel, "Quit", ButtonKind::Secondary, BUTTON_SIZE, quit);
                    panel.spawn((
                        LiveText::new(|state| {
                            let text = format!("Connecting to {}...", state.server);
                            fonts::fit_width(&text, CONTENT_WIDTH / SMALL_FONT_SIZE)
                        }),
                        theme::body_font(SMALL_FONT_SIZE),
                        LiveTextColor::new(|state| {
                            if state.is_offline {
                                theme::COLOR_DANGER_TEXT
                            } else {
                                theme::COLOR_TEXT_SECONDARY
                            }
                        }),
                        ShownWhen::new(|state| state.is_offline || state.is_connecting),
                    ));
                });
        });
}

/// Who the player is, and where they play. Shown until a server welcomes them.
fn spawn_login(section: &mut ChildSpawnerCommands, state: &GamesState) {
    section.spawn((
        Text::new("Enter your name"),
        theme::body_font(16.0),
        TextColor(theme::COLOR_TEXT_SECONDARY),
    ));
    let node = Node {
        width: Val::Px(CONTENT_WIDTH),
        margin: UiRect::bottom(Val::Px(theme::SPACING_SM)),
        ..default()
    };
    let name = &state.local_name;
    spawn_input(
        section,
        MenuInput::Name,
        name,
        MAX_NAME_LENGTH,
        node.clone(),
    );
    section.spawn((
        LiveText::new(|state| {
            address_problem(state).unwrap_or_else(|| "Address of the server".to_owned())
        }),
        LiveTextColor::new(|state| {
            if address_problem(state).is_some() {
                theme::COLOR_DANGER_TEXT
            } else {
                theme::COLOR_TEXT_SECONDARY
            }
        }),
        theme::body_font(16.0),
        TextLayout::justify(Justify::Center),
        Node {
            max_width: Val::Px(CONTENT_WIDTH),
            ..default()
        },
    ));
    // The usual one only shines through, so that it doesn't have to be deleted.
    let address = match state.server.as_str() {
        DEFAULT_ADDRESS => "",
        address => address,
    };
    spawn_input(
        section,
        MenuInput::Address,
        address,
        MAX_ADDRESS_LENGTH,
        node,
    );
    let (kind, action) = (ButtonKind::Primary, MenuButtonAction::LogIn);
    spawn_button(section, "Connect", kind, BUTTON_SIZE, action);
}

/// Why the player can't play with the address that they typed.
fn address_problem(state: &GamesState) -> Option<String> {
    let is_silent = state.is_offline;
    let silence = || is_silent.then(|| "No server answers at this address".to_owned());
    state.login_problem.clone().or_else(silence)
}

/// Spawns a field with a text in it. `node` is for its size and margins.
fn spawn_input(
    parent: &mut ChildSpawnerCommands,
    input: MenuInput,
    text: &str,
    max_length: usize,
    node: Node,
) {
    parent.spawn((
        Node {
            border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
            padding: UiRect::all(Val::Px(theme::SPACING_SM)),
            align_items: AlignItems::Center,
            ..node
        },
        BorderColor::all(theme::COLOR_PANEL_BORDER),
        BackgroundColor(theme::COLOR_BACKGROUND),
        input,
        Name::new(format!("{input:?}Input")),
        TextInput,
        TextInputValue(text.to_owned()),
        TextInputSettings {
            // It may be refused, or have to wait for a connection.
            retain_on_submit: true,
            max_length: Some(max_length as u16),
            ..default()
        },
        TextInputPlaceholder {
            value: match input {
                MenuInput::Address => DEFAULT_ADDRESS.to_owned(),
                MenuInput::Name | MenuInput::Code => String::new(),
            },
            text_color: Some(TextColor(theme::COLOR_TEXT_SECONDARY.with_alpha(0.6))),
            hide_on_focus: false,
            ..default()
        },
        TextInputTextFont(theme::body_font(20.0)),
        TextInputTextColor(TextColor(theme::COLOR_TEXT_PRIMARY)),
    ));
}

/// Who the player is now, and where. Shown once a server has welcomed them.
fn spawn_profile(section: &mut ChildSpawnerCommands) {
    section
        .spawn(Node {
            min_width: Val::Px(CONTENT_WIDTH),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: Val::Px(theme::SPACING_SM),
            margin: UiRect::bottom(Val::Px(theme::SPACING_SM)),
            ..default()
        })
        .with_children(|row| {
            let lines = Node {
                flex_direction: FlexDirection::Column,
                ..default()
            };
            row.spawn(lines).with_children(|lines| {
                lines.spawn((
                    LiveText::new(|state| format!("Playing as {}", state.local_name)),
                    theme::body_font(18.0),
                    TextColor(theme::COLOR_SUCCESS),
                    TextLayout::no_wrap(),
                ));
                lines.spawn((
                    LiveText::new(|state| {
                        // Next to the button.
                        let width = CONTENT_WIDTH - CHANGE_BUTTON_SIZE.x - theme::SPACING_SM;
                        let text = format!("on {}", state.server);
                        fonts::fit_width(&text, width / SMALL_FONT_SIZE)
                    }),
                    theme::body_font(SMALL_FONT_SIZE),
                    TextColor(theme::COLOR_TEXT_SECONDARY),
                    TextLayout::no_wrap(),
                ));
            });
            let (kind, action) = (ButtonKind::Secondary, MenuButtonAction::ChangeLogin);
            spawn_button(row, "Change", kind, CHANGE_BUTTON_SIZE, action);
        });
}

/// A game with whoever wants to play.
fn spawn_game_choice(section: &mut ChildSpawnerCommands, players: usize) {
    section.spawn((
        Text::new("Number of players"),
        theme::body_font(16.0),
        TextColor(theme::COLOR_TEXT_SECONDARY),
    ));
    section
        .spawn(Node {
            width: Val::Px(CONTENT_WIDTH),
            justify_content: JustifyContent::SpaceBetween,
            margin: UiRect::bottom(Val::Px(theme::SPACING_SM)),
            ..default()
        })
        .with_children(|row| {
            for count in PLAYERS_PER_GAME {
                let kind = player_count_kind(count, players);
                let action = MenuButtonAction::SetPlayerCount(count);
                let label = count.to_string();
                spawn_button(row, &label, kind, Vec2::splat(48.0), action);
            }
        });
    let action = MenuButtonAction::Join;
    spawn_button(
        section,
        "Join game",
        ButtonKind::Primary,
        BUTTON_SIZE,
        action,
    );
}

/// Games that are only for those who know the code.
fn spawn_private_choice(section: &mut ChildSpawnerCommands, code: Option<&str>) {
    section.spawn((
        LiveText::new(|state| {
            let problem = state.code_problem.clone();
            problem.unwrap_or_else(|| "Or enter a friend's code".to_owned())
        }),
        LiveTextColor::new(|state| {
            if state.code_problem.is_some() {
                theme::COLOR_DANGER_TEXT
            } else {
                theme::COLOR_TEXT_SECONDARY
            }
        }),
        theme::body_font(16.0),
        Node {
            margin: UiRect::top(Val::Px(theme::SPACING_MD)),
            ..default()
        },
    ));
    section
        .spawn(Node {
            width: Val::Px(CONTENT_WIDTH),
            column_gap: Val::Px(theme::SPACING_SM),
            ..default()
        })
        .with_children(|row| {
            let node = Node {
                flex_grow: 1.0,
                ..default()
            };
            let code = code.unwrap_or_default();
            spawn_input(row, MenuInput::Code, code, ROOM_CODE_LENGTH, node);
            let (kind, action) = (ButtonKind::Secondary, MenuButtonAction::JoinRoom);
            spawn_button(row, "Join", kind, CODE_BUTTON_SIZE, action);
        });
    let (kind, action) = (ButtonKind::Secondary, MenuButtonAction::CreateRoom);
    spawn_button(section, "Create private game", kind, BUTTON_SIZE, action);
}

/// Goes to the field that was clicked, or to the other one with Tab.
fn move_login_focus(
    keys: Res<ButtonInput<KeyCode>>,
    clicked: Query<(&Interaction, &MenuInput), Changed<Interaction>>,
    mut focus: ResMut<LoginFocus>,
) {
    let mut clicked = clicked
        .iter()
        .filter(|(interaction, _)| **interaction == Interaction::Pressed)
        .map(|(_, input)| *input)
        .filter(|input| *input != MenuInput::Code);
    let other = match focus.0 {
        MenuInput::Name => MenuInput::Address,
        _ => MenuInput::Name,
    };
    let with_tab = keys.just_pressed(KeyCode::Tab).then_some(other);
    if let Some(input) = clicked.next().or(with_tab) {
        focus.0 = input;
    }
}

/// What is typed goes into one field. It stands out if there are others.
fn choose_input(
    state: Res<GamesState>,
    focus: Res<LoginFocus>,
    mut inputs: Query<(&MenuInput, &mut TextInputInactive, &mut BorderColor)>,
) {
    let chosen = if is_logged_in(&state) {
        MenuInput::Code
    } else {
        focus.0
    };
    for (input, mut inactive, mut border) in &mut inputs {
        let is_inactive = *input != chosen;
        if inactive.0 != is_inactive {
            inactive.0 = is_inactive;
        }
        let color = if is_inactive || chosen == MenuInput::Code {
            theme::COLOR_PANEL_BORDER
        } else {
            theme::COLOR_ACCENT
        };
        border.set_if_neq(BorderColor::all(color));
    }
}

/// Shows the code in the way that the others see it.
fn capitalize_code(
    mut inputs: Query<
        (&MenuInput, &mut TextInputValue, &mut TextInputCursorPos),
        Changed<TextInputValue>,
    >,
) {
    for (input, mut value, mut cursor) in &mut inputs {
        let is_lower = value.0.contains(|c: char| c.is_ascii_lowercase());
        if *input == MenuInput::Code && is_lower {
            value.0.make_ascii_uppercase();
            // Otherwise the cursor would jump to the end.
            cursor.set_changed();
        }
    }
}

fn player_count_kind(count: usize, chosen: usize) -> ButtonKind {
    if count == chosen {
        ButtonKind::Selected
    } else {
        ButtonKind::Secondary
    }
}

fn update_player_count(
    players: Res<PlayerCount>,
    mut buttons: Query<(&MenuButtonAction, &mut ButtonKind)>,
) {
    for (action, mut kind) in &mut buttons {
        if let MenuButtonAction::SetPlayerCount(count) = action {
            kind.set_if_neq(player_count_kind(*count, players.0));
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn menu_action(
    mut commands: Commands,
    interaction_query: Query<
        (&Interaction, &MenuButtonAction),
        (Changed<Interaction>, With<Button>),
    >,
    mut submissions: MessageReader<TextInputSubmitMessage>,
    inputs: Query<(&MenuInput, &TextInputValue)>,
    sender: Res<MessageSender>,
    mut receiver: ResMut<NetworkReceiver>,
    mut app_exit_events: MessageWriter<AppExit>,
    mut game_state_enum: ResMut<NextState<GameStateEnum>>,
    mut state: ResMut<GamesState>,
    mut players: ResMut<PlayerCount>,
    mut toast_count: ResMut<ToastCount>,
) {
    let mut warn = |text: String| {
        let kind = ToastKind::Warning;
        spawn_toast(&mut commands, text, kind, 3.0, &mut toast_count);
    };
    let typed = |wanted: MenuInput| {
        let mut inputs = inputs.iter().filter(|(input, _)| **input == wanted);
        inputs.next().map_or("", |(_, value)| value.0.as_str())
    };
    // Enter does the same as the button that belongs to the field.
    let submitted = submissions.read().last().and_then(|_| {
        if !is_logged_in(&state) {
            Some(&MenuButtonAction::LogIn)
        } else {
            let has_code = !typed(MenuInput::Code).is_empty();
            has_code.then_some(&MenuButtonAction::JoinRoom)
        }
    });
    let pressed = interaction_query
        .iter()
        .filter(|(interaction, _)| **interaction == Interaction::Pressed)
        .map(|(_, action)| action);
    for action in submitted.into_iter().chain(pressed) {
        match action {
            MenuButtonAction::Quit => {
                app_exit_events.write(AppExit::Success);
            }
            // The next screen is already on its way.
            _ if state.game.is_some() || state.room.is_some() => {}
            MenuButtonAction::LogIn => {
                let Some(name) = clean_name(typed(MenuInput::Name)) else {
                    warn(format!(
                        "Please enter a name of 1 to {MAX_NAME_LENGTH} characters"
                    ));
                    continue;
                };
                let address = match typed(MenuInput::Address).trim() {
                    "" => DEFAULT_ADDRESS,
                    address => address,
                };
                let Some(address) = clean_address(address) else {
                    let problem = "An address looks like 192.168.1.20".to_owned();
                    state.login_problem = Some(problem);
                    continue;
                };
                state.login_problem = None;
                state.is_changing_login = false;
                let name = name.to_owned();
                let is_same = state.server == address && state.local_name == name;
                if is_same && !state.id.is_nil() {
                    continue; // Nothing was changed after all.
                }
                state.id = Uuid::nil();
                state.server.clone_from(&address);
                state.local_name.clone_from(&name);
                state.is_offline = false;
                state.is_connecting = true;
                sender.connect(&mut receiver, Login { address, name });
            }
            MenuButtonAction::SetPlayerCount(count) => players.0 = *count,
            // The server has not answered to an earlier click yet.
            _ if state.is_waiting => {}
            MenuButtonAction::ChangeLogin => state.is_changing_login = true,
            _ if state.is_offline => warn("There is no connection to the server".to_owned()),
            MenuButtonAction::Join => {
                sender.send(ClientMessage::JoinQueue { players: players.0 });
                game_state_enum.set(GameStateEnum::Game);
            }
            MenuButtonAction::JoinRoom => {
                let Some(code) = clean_code(typed(MenuInput::Code)) else {
                    state.code_problem = Some(format!("A code has {ROOM_CODE_LENGTH} characters"));
                    continue;
                };
                // The next screen has to wait until the code is accepted.
                state.code_problem = None;
                state.is_waiting = true;
                sender.send(ClientMessage::JoinRoom { code });
            }
            MenuButtonAction::CreateRoom => {
                state.is_waiting = true;
                sender.send(ClientMessage::CreateRoom);
            }
        }
    }
}

#[cfg(test)]
mod tests;
