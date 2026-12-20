use crate::communication::MessageSender;
use crate::game_state::GamesState;
use crate::ui::theme;
use bevy::prelude::*;
use shared::protocol::ClientMessage;
use std::time::Duration;

/// How long a press on "Leave" waits for the second one that confirms it.
const CONFIRM_TIME: Duration = Duration::from_secs(3);

/// What a button looks like.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ButtonKind {
    /// The one thing the player most likely wants to do.
    Primary,
    Secondary,
    /// The current choice out of several.
    Selected,
    Danger,
}

impl ButtonKind {
    fn background(self, interaction: Interaction) -> Color {
        match (self, interaction) {
            (ButtonKind::Primary, Interaction::None) => theme::COLOR_ACCENT,
            (ButtonKind::Primary, Interaction::Hovered) => theme::COLOR_ACCENT_HOVER,
            (ButtonKind::Primary, Interaction::Pressed) => theme::COLOR_ACCENT_PRESSED,
            (_, Interaction::None) => theme::COLOR_PANEL,
            (_, Interaction::Hovered) => theme::BUTTON_HOVERED,
            (_, Interaction::Pressed) => theme::BUTTON_PRESSED,
        }
    }

    fn border(self) -> Color {
        match self {
            ButtonKind::Primary | ButtonKind::Selected => theme::COLOR_ACCENT,
            ButtonKind::Secondary => theme::COLOR_PANEL_BORDER,
            ButtonKind::Danger => theme::COLOR_DANGER,
        }
    }

    fn ink(self) -> Color {
        match self {
            ButtonKind::Primary => theme::ink_for(theme::COLOR_ACCENT),
            ButtonKind::Secondary => theme::COLOR_TEXT_PRIMARY,
            ButtonKind::Selected => theme::COLOR_ACCENT,
            ButtonKind::Danger => theme::COLOR_DANGER_TEXT,
        }
    }
}

/// A button that sends this message to the server when it is pressed.
#[derive(Component)]
pub(crate) struct ActionButton(pub(crate) ClientMessage);

/// Leaves the game, once it is pressed a second time.
#[derive(Component, Default)]
pub(crate) struct LeaveButton {
    confirm: Option<Timer>,
}

/// Spawns a button. `behavior` is what tells systems what it does.
pub(crate) fn spawn_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    kind: ButtonKind,
    size: Vec2,
    behavior: impl Bundle,
) {
    parent
        .spawn((
            Button,
            Node {
                width: Val::Px(size.x),
                height: Val::Px(size.y),
                border: UiRect::all(Val::Px(theme::PANEL_BORDER_WIDTH)),
                border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(kind.background(Interaction::None)),
            BorderColor::all(kind.border()),
            Name::new(label.to_owned()),
            kind,
            behavior,
        ))
        .with_child((
            Text::new(label),
            theme::body_font(18.0),
            TextColor(kind.ink()),
        ));
}

#[allow(clippy::type_complexity)]
pub(crate) fn button_color_system(
    mut buttons: Query<
        (
            &Interaction,
            &ButtonKind,
            &Children,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        Or<(Changed<Interaction>, Changed<ButtonKind>)>,
    >,
    mut labels: Query<&mut TextColor>,
) {
    for (interaction, kind, children, mut background, mut border) in &mut buttons {
        background.0 = kind.background(*interaction);
        *border = BorderColor::all(kind.border());
        for &child in children {
            if let Ok(mut color) = labels.get_mut(child) {
                color.0 = kind.ink();
            }
        }
    }
}

pub(crate) fn action_button_system(
    buttons: Query<(&Interaction, &ActionButton), Changed<Interaction>>,
    mut state: ResMut<GamesState>,
    sender: Res<MessageSender>,
) {
    for (interaction, ActionButton(message)) in &buttons {
        if *interaction == Interaction::Pressed {
            act(message.clone(), &mut state, &sender);
        }
    }
}

/// The keys for what the player can do during their turn.
pub(crate) fn action_key_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<GamesState>,
    sender: Res<MessageSender>,
) {
    for (key, message) in [
        (KeyCode::Space, ClientMessage::Roll),
        (KeyCode::KeyB, ClientMessage::Buy),
        (KeyCode::KeyN, ClientMessage::Decline),
    ] {
        if keys.just_pressed(key) {
            act(message, &mut state, &sender);
        }
    }
}

/// Sends a message to the server, unless it is pointless right now.
fn act(message: ClientMessage, state: &mut GamesState, sender: &MessageSender) {
    let is_turn_action = match message {
        ClientMessage::Roll if state.can_roll() => true,
        ClientMessage::Buy | ClientMessage::Decline if state.can_decide() => true,
        ClientMessage::Roll | ClientMessage::Buy | ClientMessage::Decline => return,
        _ => false,
    };
    // Keeps impatient players from doing the same thing twice.
    state.is_waiting |= is_turn_action;
    sender.send(message);
}

pub(crate) fn leave_button_system(
    time: Res<Time>,
    sender: Res<MessageSender>,
    mut buttons: Query<(
        Ref<Interaction>,
        &mut LeaveButton,
        &mut ButtonKind,
        &Children,
    )>,
    mut labels: Query<&mut Text>,
) {
    for (interaction, mut button, mut kind, children) in &mut buttons {
        if let Some(timer) = &mut button.confirm {
            if timer.tick(time.delta()).is_finished() {
                button.confirm = None;
            }
        }
        if interaction.is_changed() && *interaction == Interaction::Pressed {
            if button.confirm.take().is_some() {
                sender.send(ClientMessage::LeaveGame);
            } else {
                button.confirm = Some(Timer::new(CONFIRM_TIME, TimerMode::Once));
            }
        }

        let (new_kind, label) = if button.confirm.is_some() {
            (ButtonKind::Danger, "Really leave?")
        } else {
            (ButtonKind::Secondary, "Leave")
        };
        kind.set_if_neq(new_kind);
        for &child in children {
            if let Ok(mut text) = labels.get_mut(child) {
                text.set_if_neq(Text::new(label));
            }
        }
    }
}

#[cfg(test)]
mod tests;
