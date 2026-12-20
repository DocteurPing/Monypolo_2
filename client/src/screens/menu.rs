use crate::communication::MessageSender;
use crate::game_state::GamesState;
use crate::screens::GameStateEnum;
use crate::tools::despawn_screen;
use crate::ui::buttons::{spawn_button, ButtonKind};
use crate::ui::live::{LiveText, ShownWhen};
use crate::ui::theme;
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use bevy::{app::AppExit, prelude::*};
use bevy_simple_text_input::{
    TextInput, TextInputPlugin, TextInputSettings, TextInputSubmitMessage, TextInputTextColor,
    TextInputTextFont, TextInputValue,
};
use shared::protocol::{clean_name, ClientMessage, MAX_NAME_LENGTH, PLAYERS_PER_GAME};

const CONTENT_WIDTH: f32 = 280.0;
const BUTTON_SIZE: Vec2 = Vec2::new(CONTENT_WIDTH, 52.0);

pub(crate) fn menu_plugin(app: &mut App) {
    app.add_plugins(TextInputPlugin)
        .insert_resource(PlayerCount(*PLAYERS_PER_GAME.start()))
        .add_systems(OnEnter(GameStateEnum::Menu), menu_setup)
        .add_systems(
            OnExit(GameStateEnum::Menu),
            despawn_screen::<OnMainMenuScreen>,
        )
        .add_systems(
            Update,
            (menu_action, update_player_count)
                .chain()
                .run_if(in_state(GameStateEnum::Menu)),
        );
}

// Tag component used to tag entities added on the main menu screen
#[derive(Component)]
struct OnMainMenuScreen;

/// How many players to play with.
#[derive(Resource, PartialEq, Debug)]
pub(crate) struct PlayerCount(pub(crate) usize);

// All actions that can be triggered from a button click
#[derive(Component, Clone, Copy)]
pub(crate) enum MenuButtonAction {
    SetName,
    SetPlayerCount(usize),
    Join,
    Quit,
}

/// Until the server has welcomed the player, they have no name.
fn has_name(state: &GamesState) -> bool {
    !state.id.is_nil()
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
                    panel.spawn((
                        Text::new("MONOPOLY"),
                        theme::heading_font(56.0),
                        TextColor(theme::COLOR_ACCENT),
                        Node {
                            margin: UiRect::bottom(Val::Px(theme::SPACING_MD)),
                            ..default()
                        },
                    ));
                    panel
                        .spawn((
                            column(theme::SPACING_SM),
                            ShownWhen::new(|state| !has_name(state)),
                        ))
                        .with_children(|section| spawn_name_entry(section, &state.local_name));
                    panel
                        .spawn((column(theme::SPACING_SM), ShownWhen::new(has_name)))
                        .with_children(|section| spawn_game_choice(section, players.0));
                    let quit = MenuButtonAction::Quit;
                    spawn_button(panel, "Quit", ButtonKind::Secondary, BUTTON_SIZE, quit);
                    panel.spawn((
                        LiveText::new(connection_text),
                        theme::body_font(13.0),
                        TextColor(theme::COLOR_DANGER_TEXT),
                        ShownWhen::new(|state| state.is_offline),
                    ));
                });
        });
}

/// Shown until the player has a name.
fn spawn_name_entry(section: &mut ChildSpawnerCommands, name: &str) {
    section.spawn((
        Text::new("Enter your name"),
        theme::body_font(16.0),
        TextColor(theme::COLOR_TEXT_SECONDARY),
    ));
    section.spawn((
        Node {
            width: Val::Px(CONTENT_WIDTH),
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
            padding: UiRect::all(Val::Px(theme::SPACING_SM)),
            margin: UiRect::bottom(Val::Px(theme::SPACING_SM)),
            ..default()
        },
        BorderColor::all(theme::COLOR_PANEL_BORDER),
        BackgroundColor(theme::COLOR_BACKGROUND),
        TextInput,
        TextInputValue(name.to_owned()),
        TextInputSettings {
            // It may be refused, or have to wait for a connection.
            retain_on_submit: true,
            max_length: Some(MAX_NAME_LENGTH as u16),
            ..default()
        },
        TextInputTextFont(theme::body_font(20.0)),
        TextInputTextColor(TextColor(theme::COLOR_TEXT_PRIMARY)),
    ));
    let action = MenuButtonAction::SetName;
    spawn_button(
        section,
        "Set name",
        ButtonKind::Primary,
        BUTTON_SIZE,
        action,
    );
}

/// Shown once the player has a name.
fn spawn_game_choice(section: &mut ChildSpawnerCommands, players: usize) {
    section.spawn((
        LiveText::new(|state| format!("Playing as {}", state.local_name)),
        theme::body_font(18.0),
        TextColor(theme::COLOR_SUCCESS),
        Node {
            margin: UiRect::bottom(Val::Px(theme::SPACING_MD)),
            ..default()
        },
    ));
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

fn connection_text(state: &GamesState) -> String {
    if has_name(state) || state.local_name.is_empty() {
        "Connecting to the server...".to_owned()
    } else {
        format!("Connecting to the server as {}...", state.local_name)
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
    name_input: Query<&TextInputValue, With<TextInput>>,
    sender: Res<MessageSender>,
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
    // Enter does the same as the "Set name" button.
    let has_submitted = submissions.read().count() > 0 && !has_name(&state);
    let submitted = has_submitted.then_some(&MenuButtonAction::SetName);
    let pressed = interaction_query
        .iter()
        .filter(|(interaction, _)| **interaction == Interaction::Pressed)
        .map(|(_, action)| action);
    for action in submitted.into_iter().chain(pressed) {
        match action {
            MenuButtonAction::Quit => {
                app_exit_events.write(AppExit::Success);
            }
            MenuButtonAction::SetName => {
                let Ok(value) = name_input.single() else {
                    continue;
                };
                let Some(name) = clean_name(&value.0) else {
                    warn(format!(
                        "Please enter a name of 1 to {MAX_NAME_LENGTH} characters"
                    ));
                    continue;
                };
                state.local_name = name.to_owned();
                sender.send_name(name.to_owned());
            }
            MenuButtonAction::SetPlayerCount(count) => players.0 = *count,
            MenuButtonAction::Join => {
                if state.is_offline {
                    warn("There is no connection to the server".to_owned());
                    continue;
                }
                sender.send(ClientMessage::JoinQueue { players: players.0 });
                game_state_enum.set(GameStateEnum::Game);
            }
        }
    }
}

#[cfg(test)]
mod tests;
