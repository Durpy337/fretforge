//! Optional channel performance lanes. Pitches and gates remain in the score.
use serde::{Deserialize, Serialize};

use super::{Tick, ValidationError, require};

pub const MAX_CHANNEL_EVENTS: usize = 60_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelPerformance {
    /// Zero-based source channel. Output channel allocation is independent.
    pub source_channel: u8,
    pub source_tracks: Vec<u16>,
    /// Original bank MSB and LSB combined as a 14-bit number.
    pub source_bank: u16,
    pub events: Vec<ChannelEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelEvent {
    pub tick: Tick,
    pub message: ChannelMessage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelMessage {
    Program(u8),
    Control { number: u8, value: u8 },
    PitchWheel(u16),
    Pressure(u8),
    KeyPressure { key: u8, value: u8 },
}

impl ChannelPerformance {
    pub(super) fn validate(&self, end: Tick) -> Result<(), ValidationError> {
        require(
            self.source_channel < 16
                && self.source_bank < 16_384
                && self.source_tracks.len() <= 128
                && self.source_tracks.windows(2).all(|pair| pair[0] < pair[1])
                && self.events.len() <= MAX_CHANNEL_EVENTS
                && self
                    .events
                    .windows(2)
                    .all(|pair| pair[0].tick <= pair[1].tick)
                && self.events.iter().all(|e| {
                    e.tick <= end
                        && match e.message {
                            ChannelMessage::Program(value) | ChannelMessage::Pressure(value) => {
                                value < 128
                            }
                            ChannelMessage::Control { number, value }
                            | ChannelMessage::KeyPressure { key: number, value } => {
                                number < 128 && value < 128
                            }
                            ChannelMessage::PitchWheel(value) => value < 16_384,
                        }
                }),
            || "Invalid or excessive channel performance data.".into(),
        )
    }
}
