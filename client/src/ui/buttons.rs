use crate::communication::MessageSender;
use crate::game_state::GamesState;
use crate::ui::theme;
use bevy::prelude::*;
use bevy::tasks::AsyncComputeTaskPool;
use shared::action::{Action, PlayerAction};

const BUY_BUTTON: &str = "Buy";
const SKIP_BUTTON: &str = "Skip";

#[derive(Component)]
pub(crate) struct BuyButton;

fn default_button(name: &str) -> impl Bundle {
    (
        theme::button_bundle(150.0, 65.0),
        Name::new(name.to_string()),
        BuyButton,
    )
}

/// Spawns a modal-style prompt showing the property being offered (`title`,
/// `price`) alongside the Buy/Skip buttons, so the player can see what
/// they're deciding on instead of two bare unlabeled buttons.
pub(crate) fn spawn_buy_buttons(
    commands: &mut Commands,
    games_state: &mut GamesState,
    title: String,
    price: u32,
) {
    games_state.buy_button_node_id = Some(
        commands
            .spawn(Node {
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
                    .with_children(|panel| {
                        panel.spawn((
                            Text::new(title),
                            theme::heading_font(26.0),
                            TextColor(theme::COLOR_TEXT_PRIMARY),
                        ));
                        panel.spawn((
                            Text::new(format!("Price: ${price}")),
                            theme::body_font(18.0),
                            TextColor(theme::COLOR_TEXT_SECONDARY),
                        ));
                        panel
                            .spawn(Node {
                                flex_direction: FlexDirection::Row,
                                column_gap: Val::Px(theme::SPACING_MD),
                                ..default()
                            })
                            .with_children(|row| {
                                row.spawn(default_button(BUY_BUTTON)).with_child((
                                    Text::new(BUY_BUTTON),
                                    TextColor(theme::COLOR_TEXT_PRIMARY),
                                ));
                                row.spawn(default_button(SKIP_BUTTON)).with_child((
                                    Text::new(SKIP_BUTTON),
                                    TextColor(theme::COLOR_TEXT_PRIMARY),
                                ));
                            });
                    });
            })
            .id(),
    );
}

pub(crate) fn remove_buy_buttons(mut commands: Commands, games_state: Res<GamesState>) {
    if let Some(node_id) = games_state.buy_button_node_id {
        commands.entity(node_id).despawn();
    }
}

#[allow(clippy::type_complexity)]
pub(crate) fn button_system(
    mut interaction_query: Query<
        (
            &Interaction,
            &mut BackgroundColor,
            &mut BorderColor,
            &Children,
        ),
        (Changed<Interaction>, With<BuyButton>),
    >,
    commands: Commands,
    games_state: Res<GamesState>,
    text_query: Query<&Text>,
    sender: Res<MessageSender>,
) {
    for (interaction, mut color, mut border_color, children) in &mut interaction_query {
        let text = text_query.get(children[0]).unwrap();
        if *interaction == Interaction::Pressed {
            *color = theme::BUTTON_PRESSED.into();
            *border_color = BorderColor::all(theme::COLOR_ACCENT_HOVER);
            let sender = sender.clone();
            let task_pool = AsyncComputeTaskPool::get();
            let action = if **text == BUY_BUTTON {
                Action::BuyProperty
            } else {
                Action::SkipBuyProperty
            };
            task_pool
                .spawn(async move {
                    sender
                        .0
                        .send(PlayerAction {
                            action_type: action,
                            data: None,
                        })
                        .await
                        .unwrap();
                })
                .detach();
            remove_buy_buttons(commands, games_state);
            break;
        }
    }
}
