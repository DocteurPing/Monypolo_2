//! What happened during the last turns, in the bottom left corner.

use crate::game_state::GamesState;
use crate::ui::theme;
use crate::ui::toast::ToastKind;
use bevy::prelude::*;

/// More don't fit between the corner and the board.
pub(crate) const LOG_LINES: usize = 8;
const LOG_WIDTH: f32 = 300.0;
const LOG_HEIGHT: f32 = 176.0;

/// Counted from the newest line, which is at the bottom.
#[derive(Component)]
pub(crate) struct LogLine(pub(crate) usize);

#[derive(Component)]
pub(crate) struct EventLog;

pub(crate) fn spawn_event_log(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(theme::SPACING_MD),
            left: Val::Px(theme::SPACING_MD),
            width: Val::Px(LOG_WIDTH),
            height: Val::Px(LOG_HEIGHT),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::End,
            row_gap: Val::Px(2.0),
            // Long lines wrap, and push the oldest ones out.
            overflow: Overflow::clip(),
            ..default()
        },
        EventLog,
        Name::new("EventLog"),
    ))
    .with_children(|log| {
        for line in (0..LOG_LINES).rev() {
            log.spawn((
                Text::default(),
                theme::body_font(13.0),
                TextColor(theme::COLOR_TEXT_SECONDARY),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                LogLine(line),
            ));
        }
    });
}

pub(crate) fn event_log_system(
    state: Res<GamesState>,
    mut lines: Query<(&LogLine, &mut Text, &mut TextColor)>,
) {
    for (LogLine(age), mut text, mut color) in &mut lines {
        let Some((content, kind)) = state.log.iter().rev().nth(*age) else {
            text.set_if_neq(Text::default());
            continue;
        };
        if text.0 != *content {
            text.0.clone_from(content);
        }
        color.set_if_neq(TextColor(match kind {
            ToastKind::Info => theme::COLOR_TEXT_SECONDARY,
            kind => kind.color(),
        }));
    }
}

/// Hides the old lines that were pushed out, instead of showing half of them.
pub(crate) fn fit_log_system(
    logs: Query<(&ComputedNode, &UiGlobalTransform, &Children), With<EventLog>>,
    mut lines: Query<(&ComputedNode, &UiGlobalTransform, &mut Visibility), With<LogLine>>,
) {
    for (log, log_place, children) in &logs {
        let top = log_place.translation.y - log.size.y / 2.0;
        for &child in children {
            let Ok((line, place, mut visibility)) = lines.get_mut(child) else {
                continue;
            };
            // Sizes are rounded to whole pixels.
            let fits = place.translation.y - line.size.y / 2.0 >= top - 1.0;
            visibility.set_if_neq(if fits {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}
