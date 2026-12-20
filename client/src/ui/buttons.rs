use crate::communication::MessageSender;
use crate::game_state::GamesState;
use crate::ui::theme;
use bevy::prelude::*;
use shared::protocol::ClientMessage;

/// A button that sends this message to the server when it is pressed.
#[derive(Component)]
pub(crate) struct ActionButton(ClientMessage);

/// Tells how many players want a rematch.
#[derive(Component)]
pub(crate) struct RematchText;

pub(crate) fn spawn_action_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    message: ClientMessage,
) {
    parent
        .spawn((
            theme::button_bundle(150.0, 65.0),
            Name::new(label.to_owned()),
            ActionButton(message),
        ))
        .with_child((Text::new(label), TextColor(theme::COLOR_TEXT_PRIMARY)));
}

/// Spawns a panel in the middle of the screen, filled in by `content`.
fn spawn_panel(commands: &mut Commands, content: impl FnOnce(&mut ChildSpawnerCommands)) -> Entity {
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::all(Val::Px(theme::SPACING_LG)),
                        border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                        border_radius: theme::panel_radius(),
                        row_gap: Val::Px(theme::SPACING_MD),
                        ..default()
                    },
                    theme::panel_style(),
                ))
                .with_children(content);
        })
        .id()
}

fn spawn_title(panel: &mut ChildSpawnerCommands, title: impl Into<String>) {
    panel.spawn((
        Text::new(title),
        theme::heading_font(26.0),
        TextColor(theme::COLOR_TEXT_PRIMARY),
    ));
}

fn spawn_button_row(
    panel: &mut ChildSpawnerCommands,
    buttons: impl IntoIterator<Item = (&'static str, ClientMessage)>,
) {
    panel
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(theme::SPACING_MD),
            ..default()
        })
        .with_children(|row| {
            for (label, message) in buttons {
                spawn_action_button(row, label, message);
            }
        });
}

/// Spawns a modal-style prompt showing the property being offered (`title`,
/// `price`) alongside the Buy/Skip buttons, so the player can see what
/// they're deciding on instead of two bare unlabeled buttons.
pub(crate) fn spawn_buy_prompt(commands: &mut Commands, title: &str, price: u32) -> Entity {
    spawn_panel(commands, |panel| {
        spawn_title(panel, title);
        panel.spawn((
            Text::new(format!("Price: ${price}")),
            theme::body_font(18.0),
            TextColor(theme::COLOR_TEXT_SECONDARY),
        ));
        spawn_button_row(
            panel,
            [
                ("Buy", ClientMessage::Buy),
                ("Skip", ClientMessage::Decline),
            ],
        );
    })
}

/// Spawns the panel shown once the game is over.
pub(crate) fn spawn_game_over_panel(commands: &mut Commands, title: String) -> Entity {
    spawn_panel(commands, |panel| {
        spawn_title(panel, title);
        panel.spawn((
            Text::new(""),
            theme::body_font(18.0),
            TextColor(theme::COLOR_TEXT_SECONDARY),
            RematchText,
        ));
        spawn_button_row(
            panel,
            [
                ("Rematch", ClientMessage::Rematch),
                ("Menu", ClientMessage::LeaveGame),
            ],
        );
    })
}

pub(crate) fn rematch_text_system(
    state: Res<GamesState>,
    mut texts: Query<&mut Text, With<RematchText>>,
) {
    for mut text in &mut texts {
        text.0 = match state.rematch {
            Some((_, players)) if players < 2 => "The other players have left".to_owned(),
            Some((ready, players)) if ready > 0 => {
                format!("{ready} of {players} players want a rematch")
            }
            _ => String::new(),
        };
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn action_button_system(
    mut buttons: Query<
        (
            &Interaction,
            &ActionButton,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        Changed<Interaction>,
    >,
    mut commands: Commands,
    mut state: ResMut<GamesState>,
    sender: Res<MessageSender>,
) {
    for (interaction, ActionButton(message), mut color, mut border_color) in &mut buttons {
        if *interaction != Interaction::Pressed {
            *color = theme::BUTTON_NORMAL.into();
            *border_color = BorderColor::all(theme::COLOR_PANEL_BORDER);
            continue;
        }
        *color = theme::BUTTON_PRESSED.into();
        *border_color = BorderColor::all(theme::COLOR_ACCENT_HOVER);
        sender.send(message.clone());
        if matches!(message, ClientMessage::Buy | ClientMessage::Decline) {
            // Answered. It comes back if the server rejects the answer.
            if let Some(prompt) = state.entities.buy_prompt.take() {
                commands.entity(prompt).despawn();
            }
        }
    }
}
