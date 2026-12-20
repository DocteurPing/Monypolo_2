use crate::ui::theme;
use bevy::prelude::*;

const TOAST_OFFSET: f32 = 36.0;
/// Below the button in the top right corner. Anywhere else they would cover the
/// players or the board.
const TOAST_TOP_PADDING: f32 = 64.0;
/// The oldest ones make room for new ones.
const MAX_TOASTS: usize = 3;
const TOAST_FONT_SIZE: f32 = 15.0;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Warning,
    Danger,
}

impl ToastKind {
    pub(crate) fn color(self) -> Color {
        match self {
            ToastKind::Info => theme::COLOR_INFO,
            ToastKind::Success => theme::COLOR_SUCCESS,
            ToastKind::Warning => theme::COLOR_WARNING,
            ToastKind::Danger => theme::COLOR_DANGER_TEXT,
        }
    }
}

#[derive(Component)]
pub(crate) struct Toast {
    timer: Timer,
    // Monotonic spawn order, used to keep toasts stacked in the order they
    // appeared regardless of which one happens to expire first.
    order: u64,
}

#[derive(Resource, Debug, Default)]
pub(crate) struct ToastCount(pub usize);

pub(crate) fn spawn_toast(
    commands: &mut Commands,
    message: String,
    kind: ToastKind,
    duration: f32,
    toast_count: &mut ToastCount,
) {
    let order = toast_count.0 as u64;
    toast_count.0 += 1;

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(TOAST_TOP_PADDING),
                right: Val::Px(theme::SPACING_MD),
                padding: UiRect::axes(Val::Px(theme::SPACING_SM), Val::Px(4.0)),
                border: UiRect::all(Val::Px(2.0)),
                border_radius: theme::panel_radius(),
                ..default()
            },
            theme::panel_style(),
            GlobalZIndex(1),
            Toast {
                timer: Timer::from_seconds(duration, TimerMode::Once),
                order,
            },
        ))
        .with_child((
            Text::new(message),
            theme::body_font(TOAST_FONT_SIZE),
            TextColor(kind.color()),
        ));
}

pub(crate) fn update_toasts(
    mut commands: Commands,
    time: Res<Time>,
    mut toasts: Query<(Entity, &mut Toast)>,
    mut nodes: Query<&mut Node, With<Toast>>,
) {
    for (_, mut toast) in &mut toasts {
        toast.timer.tick(time.delta());
    }

    let mut remaining: Vec<(Entity, u64)> = Vec::new();
    for (entity, toast) in &toasts {
        if toast.timer.is_finished() {
            commands.entity(entity).despawn();
        } else {
            remaining.push((entity, toast.order));
        }
    }
    remaining.sort_by_key(|&(_, order)| order);
    let excess = remaining.len().saturating_sub(MAX_TOASTS);
    for (entity, _) in remaining.drain(..excess) {
        commands.entity(entity).despawn();
    }

    for (index, (entity, _)) in remaining.into_iter().enumerate() {
        if let Ok(mut node) = nodes.get_mut(entity) {
            node.top = Val::Px(TOAST_TOP_PADDING + index as f32 * TOAST_OFFSET);
        }
    }
}

#[cfg(test)]
mod tests;
