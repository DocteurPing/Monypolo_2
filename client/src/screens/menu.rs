use crate::communication::MessageSender;
use crate::game_state::GamesState;
use crate::screens::GameStateEnum;
use crate::tools::despawn_screen;
use crate::ui::theme;
use crate::ui::toast::{spawn_toast, ToastCount, ToastKind};
use bevy::{app::AppExit, prelude::*};
use bevy_simple_text_input::{
    TextInput, TextInputPlugin, TextInputTextColor, TextInputTextFont, TextInputValue,
};
use shared::protocol::{clean_name, ClientMessage, MAX_NAME_LENGTH};

/// How many players to play with. There is no way to choose this yet.
const PLAYERS: usize = 2;

// This plugin manages the menu, with 5 different screens:
// - a main menu with "New Game", "Settings", "Quit"
// - a settings menu with two submenus and a back button
// - two settings screen with a setting that can be set and a back button
pub fn menu_plugin(app: &mut App) {
    app
        // At start, the menu is not enabled. This will be changed in `menu_setup` when
        // entering the `GameState::Menu` state.
        // Current screen in the menu is handled by an independent state from `GameState`
        .init_state::<MenuState>()
        .add_plugins(TextInputPlugin)
        .add_systems(OnEnter(GameStateEnum::Menu), menu_setup)
        .add_systems(OnExit(GameStateEnum::Menu), menu_close)
        // Systems to handle the main menu screen
        .add_systems(OnEnter(MenuState::Main), main_menu_setup)
        .add_systems(OnExit(MenuState::Main), despawn_screen::<OnMainMenuScreen>)
        // Common systems to all screens that handles buttons behavior
        .add_systems(
            Update,
            (menu_action, button_system, update_name_section).run_if(in_state(GameStateEnum::Menu)),
        );
}

// State used for the current menu screen
#[derive(Clone, Copy, Default, Eq, PartialEq, Debug, Hash, States)]
enum MenuState {
    Main,
    #[default]
    Disabled,
}

// Tag component used to tag entities added on the main menu screen
#[derive(Component)]
struct OnMainMenuScreen;

// Tag component used to mark which setting is currently selected
#[derive(Component)]
struct SelectedOption;

// The name-entry controls, shown until a name has been confirmed.
#[derive(Component)]
struct NameEntrySection;

// The "name confirmed" controls (display + Join Game button), shown only
// once the server has assigned this client a player id.
#[derive(Component)]
struct NameConfirmedSection;

#[derive(Component)]
struct PlayingAsText;

// All actions that can be triggered from a button click
#[derive(Component)]
enum MenuButtonAction {
    SetName,
    Join,
    Quit,
}

// This system handles changing all buttons color based on mouse interaction
#[allow(clippy::type_complexity)]
fn button_system(
    mut interaction_query: Query<
        (&Interaction, &mut BackgroundColor, Option<&SelectedOption>),
        (Changed<Interaction>, With<Button>),
    >,
) {
    for (interaction, mut background_color, selected) in &mut interaction_query {
        *background_color = match (*interaction, selected) {
            (Interaction::Pressed, _) | (Interaction::None, Some(_)) => {
                theme::BUTTON_PRESSED.into()
            }
            (Interaction::Hovered, Some(_)) => theme::COLOR_ACCENT_HOVER.into(),
            (Interaction::Hovered, None) => theme::BUTTON_HOVERED.into(),
            (Interaction::None, None) => theme::BUTTON_NORMAL.into(),
        }
    }
}

fn menu_setup(mut menu_state: ResMut<NextState<MenuState>>) {
    menu_state.set(MenuState::Main);
}

fn menu_close(mut menu_state: ResMut<NextState<MenuState>>) {
    menu_state.set(MenuState::Disabled);
}

fn main_menu_setup(mut commands: Commands) {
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
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::all(Val::Px(theme::SPACING_XL)),
                        border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                        border_radius: theme::panel_radius(),
                        row_gap: Val::Px(theme::SPACING_MD),
                        ..default()
                    },
                    theme::panel_style(),
                ))
                .with_children(|parent| {
                    // Game title
                    parent.spawn((
                        Text::new("MONOPOLY"),
                        theme::heading_font(56.0),
                        TextColor(theme::COLOR_ACCENT),
                        Node {
                            margin: UiRect::bottom(Val::Px(theme::SPACING_MD)),
                            ..default()
                        },
                    ));

                    // Name entry: text input + "Set Name" button.
                    parent
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                row_gap: Val::Px(theme::SPACING_MD),
                                ..default()
                            },
                            NameEntrySection,
                        ))
                        .with_children(|parent| {
                            parent.spawn((
                                Text::new("Enter your name"),
                                theme::body_font(16.0),
                                TextColor(theme::COLOR_TEXT_SECONDARY),
                            ));
                            parent.spawn((
                                Node {
                                    width: Val::Px(240.0),
                                    border: UiRect::all(Val::Px(2.0)),
                                    padding: UiRect::all(Val::Px(theme::SPACING_SM)),
                                    ..default()
                                },
                                BorderColor::all(theme::COLOR_ACCENT),
                                BackgroundColor(theme::COLOR_BACKGROUND),
                                TextInput,
                                TextInputTextFont(TextFont::from_font_size(24.)),
                                TextInputTextColor(TextColor(theme::COLOR_TEXT_PRIMARY)),
                            ));
                            parent
                                .spawn((
                                    theme::button_bundle(220.0, 60.0),
                                    MenuButtonAction::SetName,
                                ))
                                .with_child((
                                    Text::new("Set Name"),
                                    theme::body_font(24.0),
                                    TextColor(theme::COLOR_TEXT_PRIMARY),
                                ));
                        });

                    // Name confirmed: shown only once the server has assigned an id.
                    parent
                        .spawn((
                            Node {
                                display: Display::None,
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                row_gap: Val::Px(theme::SPACING_MD),
                                ..default()
                            },
                            NameConfirmedSection,
                        ))
                        .with_children(|parent| {
                            parent.spawn((
                                Text::new(""),
                                theme::body_font(18.0),
                                TextColor(theme::COLOR_SUCCESS),
                                PlayingAsText,
                            ));
                            parent
                                .spawn((theme::button_bundle(220.0, 60.0), MenuButtonAction::Join))
                                .with_child((
                                    Text::new("Join Game"),
                                    theme::body_font(24.0),
                                    TextColor(theme::COLOR_TEXT_PRIMARY),
                                ));
                        });

                    parent
                        .spawn((theme::button_bundle(220.0, 60.0), MenuButtonAction::Quit))
                        .with_child((
                            Text::new("Quit"),
                            theme::body_font(24.0),
                            TextColor(theme::COLOR_TEXT_PRIMARY),
                        ));
                });
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn menu_action(
    mut commands: Commands,
    interaction_query: Query<
        (&Interaction, &MenuButtonAction),
        (Changed<Interaction>, With<Button>),
    >,
    name_input: Query<&TextInputValue, With<TextInput>>,
    sender: Res<MessageSender>,
    mut app_exit_events: MessageWriter<AppExit>,
    mut game_state_enum: ResMut<NextState<GameStateEnum>>,
    mut state: ResMut<GamesState>,
    mut toast_count: ResMut<ToastCount>,
) {
    for (interaction, menu_button_action) in &interaction_query {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match menu_button_action {
            MenuButtonAction::Quit => {
                app_exit_events.write(AppExit::Success);
            }
            MenuButtonAction::SetName => {
                let Ok(value) = name_input.single() else {
                    continue;
                };
                let Some(name) = clean_name(&value.0) else {
                    spawn_toast(
                        &mut commands,
                        format!("Please enter a name of 1 to {MAX_NAME_LENGTH} characters"),
                        ToastKind::Warning,
                        3.0,
                        &mut toast_count,
                    );
                    break;
                };
                state.local_name = name.to_owned();
                sender.send_name(name.to_owned());
                break;
            }
            MenuButtonAction::Join => {
                if state.id.is_nil() || state.is_offline {
                    let problem = if state.is_offline {
                        "There is no connection to the server"
                    } else {
                        "Please set a name first"
                    };
                    spawn_toast(
                        &mut commands,
                        problem.to_owned(),
                        ToastKind::Warning,
                        3.0,
                        &mut toast_count,
                    );
                    break;
                }
                sender.send(ClientMessage::JoinQueue { players: PLAYERS });
                game_state_enum.set(GameStateEnum::Game);
            }
        }
    }
}

// Swaps the name-entry controls for the "name confirmed" display + Join
// Game button once the server has assigned this client a player id.
#[allow(clippy::type_complexity)]
fn update_name_section(
    state: Res<GamesState>,
    mut entry_query: Query<&mut Node, (With<NameEntrySection>, Without<NameConfirmedSection>)>,
    mut confirmed_query: Query<&mut Node, (With<NameConfirmedSection>, Without<NameEntrySection>)>,
    mut text_query: Query<&mut Text, With<PlayingAsText>>,
) {
    let confirmed = !state.id.is_nil();
    for mut node in &mut entry_query {
        node.display = if confirmed {
            Display::None
        } else {
            Display::Flex
        };
    }
    for mut node in &mut confirmed_query {
        node.display = if confirmed {
            Display::Flex
        } else {
            Display::None
        };
    }
    if confirmed {
        for mut text in &mut text_query {
            text.0 = format!("Playing as: {}", state.local_name);
        }
    }
}
