//! What is heard of the game. The sounds that matter most are for players who
//! look away while the others play: their turn starts, or they get an offer.

use crate::communication::receive_messages;
use crate::game_state::GamesState;
use crate::ui::actions;
use crate::ui::buttons::{spawn_live_button, ActionButton, ButtonKind};
use crate::ui::live::LiveText;
use crate::ui::tones::{Part, Tone, Voice};
use bevy::audio::{AddAudioSource, AudioPlugin};
use bevy::prelude::*;
use shared::protocol::GameEvent;
use std::cmp::Ordering;
use std::collections::HashMap;

/// More would still be playing when something else happens.
const MOST_SOUNDS: usize = 2;
/// Seconds between two sounds.
const PAUSE: f32 = 0.06;
const BUTTON_SIZE: Vec2 = Vec2::new(130.0, 40.0);

/// From the least to the most important one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Sound {
    Dice,
    Bid,
    Buy,
    Build,
    Card,
    Pay,
    Receive,
    Jail,
    MyTurn,
    TradeOffer,
    Win,
}

/// What is about to be heard.
#[derive(Debug, Default)]
pub(crate) struct Sounds {
    pub(crate) is_muted: bool,
    /// In the order they are played.
    waiting: Vec<Sound>,
}

impl Sounds {
    /// Plays a sound after those that are waiting already. If there are too
    /// many, the least important one is dropped.
    pub(crate) fn add(&mut self, sound: Sound) {
        if self.is_muted || self.waiting.contains(&sound) {
            return;
        }
        self.waiting.push(sound);
        if self.waiting.len() > MOST_SOUNDS {
            let least = self.waiting.iter().min().copied();
            self.waiting.retain(|sound| Some(*sound) != least);
        }
    }

    /// The same setting, with nothing that is waiting.
    pub(crate) fn emptied(&self) -> Self {
        Sounds {
            is_muted: self.is_muted,
            ..default()
        }
    }

    pub(crate) fn toggle(&mut self) {
        self.is_muted = !self.is_muted;
        self.waiting.clear();
    }
}

/// What this player hears when something happens. Everyone hears what happens on
/// the board, but only their own money.
pub(crate) fn sound_of(event: &GameEvent, state: &GamesState) -> Option<Sound> {
    let me = state.id;
    match event {
        GameEvent::DiceRolled { .. } => Some(Sound::Dice),
        GameEvent::BidPlaced { .. } => Some(Sound::Bid),
        GameEvent::PropertyBought { .. } | GameEvent::AuctionWon { .. } => Some(Sound::Buy),
        GameEvent::HouseBuilt { .. } => Some(Sound::Build),
        GameEvent::CardDrawn { .. } => Some(Sound::Card),
        GameEvent::SentToJail { .. } => Some(Sound::Jail),
        // After a double, the player is still looking.
        GameEvent::TurnStarted { player } => {
            (*player == me && !state.rolls_again).then_some(Sound::MyTurn)
        }
        GameEvent::TradeOffered { trade } => (trade.to == me).then_some(Sound::TradeOffer),
        GameEvent::GameOver { winner } => (*winner == me).then_some(Sound::Win),

        GameEvent::GoMoneyReceived { player, .. }
        | GameEvent::PrizeReceived { player, .. }
        | GameEvent::HousesSold { player, .. }
        | GameEvent::TileMortgaged { player, .. } => (*player == me).then_some(Sound::Receive),
        GameEvent::TaxPaid { player, .. }
        | GameEvent::FinePaid { player, .. }
        | GameEvent::MortgageLifted { player, .. } => (*player == me).then_some(Sound::Pay),
        GameEvent::RentPaid { player, owner, .. } => payment(*player == me, *owner == me),
        GameEvent::GiftPaid { player, to, .. } => payment(*player == me, *to == me),
        // Both sides may give money. What is left of it counts.
        GameEvent::TradeDone { trade } => match trade.give.money.cmp(&trade.take.money) {
            Ordering::Greater => payment(trade.from == me, trade.to == me),
            Ordering::Less => payment(trade.to == me, trade.from == me),
            Ordering::Equal => None,
        },

        GameEvent::TurnTimedOut { .. }
        | GameEvent::Moved { .. }
        | GameEvent::BuyOffered { .. }
        | GameEvent::BuyDeclined { .. }
        | GameEvent::AuctionStarted { .. }
        | GameEvent::AuctionPassed { .. }
        | GameEvent::AuctionFailed { .. }
        | GameEvent::TradeDeclined { .. }
        | GameEvent::TradeWithdrawn { .. }
        | GameEvent::JailCardUsed { .. }
        | GameEvent::PaymentDue { .. }
        | GameEvent::FreedFromJail { .. }
        | GameEvent::WentBankrupt { .. }
        | GameEvent::PlayerDisconnected { .. }
        | GameEvent::PlayerReconnected { .. }
        | GameEvent::PlayerLeft { .. } => None,
    }
}

/// For money that goes from one player to another.
fn payment(is_payer: bool, is_receiver: bool) -> Option<Sound> {
    if is_payer {
        Some(Sound::Pay)
    } else {
        is_receiver.then_some(Sound::Receive)
    }
}

// Notes, in hertz. They are all from the same chord, so that sounds that follow
// each other fit together. Only the trade offer has another one, to stand out.
const G4: f32 = 392.0;
const C5: f32 = 523.3;
const E5: f32 = 659.3;
const G5: f32 = 784.0;
const A5: f32 = 880.0;
const C6: f32 = 1046.5;
const E6: f32 = 1318.5;

impl Sound {
    fn tone(self) -> Tone {
        let part = |voice, start, pitch, seconds, volume| Part {
            voice,
            start,
            pitch,
            seconds,
            volume,
        };
        let bell = |start, pitch, seconds, volume| part(Voice::Bell, start, pitch, seconds, volume);
        let wood = |start, pitch, seconds, volume| part(Voice::Wood, start, pitch, seconds, volume);
        let parts: &[Part] = match self {
            // As long as the dice tumble.
            Sound::Dice => &[
                wood(0.0, 900.0, 0.06, 0.2),
                wood(0.07, 760.0, 0.06, 0.16),
                wood(0.14, 980.0, 0.06, 0.18),
                wood(0.2, 700.0, 0.06, 0.13),
                wood(0.29, 820.0, 0.06, 0.1),
            ],
            Sound::Bid => &[bell(0.0, G5, 0.15, 0.16)],
            // Like an old cash register.
            Sound::Buy => &[
                wood(0.0, 320.0, 0.08, 0.2),
                bell(0.06, C6, 0.3, 0.11),
                bell(0.12, E6, 0.35, 0.11),
            ],
            // Hammering.
            Sound::Build => &[
                wood(0.0, 260.0, 0.1, 0.24),
                wood(0.13, 260.0, 0.1, 0.2),
                wood(0.26, 210.0, 0.12, 0.26),
            ],
            Sound::Card => &[part(Voice::Paper, 0.0, 1500.0, 0.2, 0.22)],
            Sound::Pay => &[bell(0.0, G5, 0.16, 0.14), bell(0.1, C5, 0.25, 0.16)],
            Sound::Receive => &[bell(0.0, C5, 0.16, 0.16), bell(0.1, G5, 0.25, 0.14)],
            // A heavy door that falls shut.
            Sound::Jail => &[
                wood(0.0, 120.0, 0.2, 0.2),
                part(Voice::Metal, 0.0, 165.0, 0.6, 0.2),
                part(Voice::Metal, 0.17, 147.0, 0.5, 0.14),
            ],
            Sound::MyTurn => &[
                bell(0.0, C5, 0.45, 0.2),
                bell(0.12, E5, 0.45, 0.2),
                bell(0.24, G5, 0.55, 0.2),
            ],
            // Like a doorbell that rings twice.
            Sound::TradeOffer => &[
                bell(0.0, E5, 0.2, 0.24),
                bell(0.1, A5, 0.25, 0.24),
                bell(0.32, E5, 0.2, 0.24),
                bell(0.42, A5, 0.35, 0.24),
            ],
            Sound::Win => &[
                bell(0.0, G4, 0.25, 0.18),
                bell(0.12, C5, 0.25, 0.18),
                bell(0.24, E5, 0.25, 0.18),
                bell(0.36, C5, 1.0, 0.1),
                bell(0.36, E5, 1.0, 0.1),
                bell(0.36, G5, 1.0, 0.12),
                bell(0.5, C6, 0.9, 0.1),
            ],
        };
        Tone::mix(parts)
    }
}

pub(crate) fn sound_plugin(app: &mut App) {
    if app.is_plugin_added::<AudioPlugin>() {
        app.add_audio_source::<Tone>();
    } else {
        app.init_asset::<Tone>(); // Tests are silent.
    }
    app.add_systems(Update, play_sounds.after(receive_messages));
}

/// A sound that is being played.
#[derive(Component)]
struct Playing(Timer);

/// Plays what is waiting, one sound after the other. The end of a sound doesn't
/// depend on Bevy: without an audio device, it never starts to play.
fn play_sounds(
    time: Res<Time>,
    mut commands: Commands,
    mut state: ResMut<GamesState>,
    mut playing: Query<(Entity, &mut Playing)>,
    mut tones: ResMut<Assets<Tone>>,
    mut known: Local<HashMap<Sound, (Handle<Tone>, f32)>>,
) {
    for (entity, mut playing) in &mut playing {
        let is_over = playing.0.tick(time.delta()).is_finished();
        if !is_over && !state.sounds.is_muted {
            return;
        }
        commands.entity(entity).despawn();
    }
    if state.sounds.waiting.is_empty() {
        return;
    }
    let sound = state.sounds.waiting.remove(0);
    let (tone, seconds) = known.entry(sound).or_insert_with(|| {
        let tone = sound.tone();
        let seconds = tone.seconds();
        (tones.add(tone), seconds)
    });
    commands.spawn((
        AudioPlayer(tone.clone()),
        Playing(Timer::from_seconds(*seconds + PAUSE, TimerMode::Once)),
        Name::new(format!("Sound_{sound:?}")),
    ));
}

/// Turns the sound off and on again. `key` is added to the label, where there is
/// one that does the same.
pub(crate) fn spawn_mute_button(parent: &mut ChildSpawnerCommands, key: &'static str) {
    let label = LiveText::new(move |state| {
        let action = if state.sounds.is_muted {
            "Unmute"
        } else {
            "Mute"
        };
        format!("{action}{key}")
    });
    let toggle = ActionButton::new(actions::toggle_sound);
    let kind = ButtonKind::Secondary;
    spawn_live_button(parent, "Mute", label, kind, BUTTON_SIZE, toggle);
}

#[cfg(test)]
mod tests;
