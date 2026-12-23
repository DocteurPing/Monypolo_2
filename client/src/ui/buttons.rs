use crate::communication::MessageSender;
use crate::game_state::GamesState;
use crate::ui::actions::{self, act, Action};
use crate::ui::live::{Live, LiveText};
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
    /// On cream paper, like the title deeds.
    Paper,
}

impl ButtonKind {
    fn background(self, interaction: Interaction) -> Color {
        match (self, interaction) {
            (ButtonKind::Primary, Interaction::None) => theme::COLOR_ACCENT,
            (ButtonKind::Primary, Interaction::Hovered) => theme::COLOR_ACCENT_HOVER,
            (ButtonKind::Primary, Interaction::Pressed) => theme::COLOR_ACCENT_PRESSED,
            (ButtonKind::Paper, Interaction::None) => Color::NONE,
            (ButtonKind::Paper, Interaction::Hovered) => theme::COLOR_DEED_EDGE.with_alpha(0.22),
            (ButtonKind::Paper, Interaction::Pressed) => theme::COLOR_DEED_EDGE.with_alpha(0.4),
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
            ButtonKind::Paper => theme::COLOR_DEED_EDGE,
        }
    }

    fn ink(self) -> Color {
        match self {
            ButtonKind::Primary => theme::ink_for(theme::COLOR_ACCENT),
            ButtonKind::Secondary => theme::COLOR_TEXT_PRIMARY,
            ButtonKind::Selected => theme::COLOR_ACCENT,
            ButtonKind::Danger => theme::COLOR_DANGER_TEXT,
            ButtonKind::Paper => theme::COLOR_DEED_INK,
        }
    }
}

/// A button that does what the function returns. It is hidden as long as that is
/// nothing.
#[derive(Component)]
pub(crate) struct ActionButton(Live<Option<Action>>);

impl ActionButton {
    pub(crate) fn new(
        action: impl Fn(&GamesState) -> Option<Action> + Send + Sync + 'static,
    ) -> Self {
        ActionButton(Live::new(action))
    }

    /// Always sends this message.
    pub(crate) fn sending(message: ClientMessage) -> Self {
        ActionButton::new(move |_| Some(Action::Send(message.clone())))
    }

    pub(crate) fn action(&self, state: &GamesState) -> Option<Action> {
        self.0.get(state)
    }
}

/// Leaves the game, once it is pressed a second time.
#[derive(Component, Default)]
pub(crate) struct LeaveButton {
    confirm: Option<Timer>,
}

/// Buttons that are less high than this have a smaller text.
const SMALL_BUTTON_HEIGHT: f32 = 40.0;

fn button_text(kind: ButtonKind, size: Vec2) -> impl Bundle {
    let is_small = size.y < SMALL_BUTTON_HEIGHT;
    let size = if is_small { 13.0 } else { 18.0 };
    (
        // Dark letters on brass look thinner than light ones on the panel.
        if kind == ButtonKind::Primary {
            theme::heading_font(size)
        } else {
            theme::strong_font(size)
        },
        TextColor(kind.ink()),
        TextLayout::no_wrap(),
    )
}

fn button(name: &str, kind: ButtonKind, size: Vec2) -> impl Bundle {
    // Paper is thin.
    let border = if kind == ButtonKind::Paper {
        1.0
    } else {
        theme::PANEL_BORDER_WIDTH
    };
    (
        Button,
        Node {
            width: Val::Px(size.x),
            height: Val::Px(size.y),
            border: UiRect::all(Val::Px(border)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS_SM)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(kind.background(Interaction::None)),
        BorderColor::all(kind.border()),
        Name::new(name.to_owned()),
        kind,
    )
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
        .spawn((button(label, kind, size), behavior))
        .with_child((Text::new(label), button_text(kind, size)));
}

/// Spawns a button whose label depends on the state of the game.
pub(crate) fn spawn_live_button(
    parent: &mut ChildSpawnerCommands,
    name: &str,
    label: LiveText,
    kind: ButtonKind,
    size: Vec2,
    behavior: impl Bundle,
) {
    parent
        .spawn((button(name, kind, size), behavior))
        .with_child((label, button_text(kind, size)));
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
    for (interaction, button) in &buttons {
        if *interaction == Interaction::Pressed {
            if let Some(action) = button.action(&state) {
                act(action, &mut state, &sender);
            }
        }
    }
}

/// A key does the first of these that is possible.
type KeyActions = &'static [fn(&GamesState) -> Option<Action>];

const KEYS: [(KeyCode, KeyActions); 9] = [
    (KeyCode::Space, &[actions::roll]),
    (KeyCode::KeyB, &[actions::buy, actions::lowest_bid]),
    (
        KeyCode::KeyN,
        &[actions::decline, actions::pass_auction, |state| {
            actions::answer_trade(state, false)
        }],
    ),
    (KeyCode::KeyY, &[|state| actions::answer_trade(state, true)]),
    (KeyCode::KeyP, &[actions::pay_jail_fine]),
    (KeyCode::KeyC, &[actions::use_jail_card]),
    (
        KeyCode::KeyT,
        &[
            actions::withdraw_trade,
            actions::open_trade,
            actions::close_trade,
        ],
    ),
    (KeyCode::Enter, &[actions::offer_trade]),
    // Not M: French keyboards have it somewhere else, and it minimizes the
    // window together with Command on a Mac.
    (KeyCode::KeyV, &[actions::toggle_sound]),
];

pub(crate) fn action_key_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<GamesState>,
    sender: Res<MessageSender>,
) {
    for (key, possible) in KEYS {
        if keys.just_pressed(key) {
            if let Some(action) = possible.iter().find_map(|action| action(&state)) {
                act(action, &mut state, &sender);
            }
        }
    }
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
