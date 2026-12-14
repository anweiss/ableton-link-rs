use core::mem;

use alloc::vec::Vec;
use chrono::Duration;

use crate::encoding::{self, Decode, Encode};

use super::{
    beats::Beats, encoding::PayloadEntryHeader, ghostxform::GhostXForm, timeline::Timeline, Result,
};

pub const START_STOP_STATE_HEADER_KEY: u32 = u32::from_be_bytes(*b"stst");
pub const START_STOP_STATE_SIZE: u32 =
    (mem::size_of::<bool>() + mem::size_of::<Beats>() + mem::size_of::<u64>()) as u32;
pub const START_STOP_STATE_HEADER: PayloadEntryHeader = PayloadEntryHeader {
    key: START_STOP_STATE_HEADER_KEY,
    size: START_STOP_STATE_SIZE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartStopState {
    pub is_playing: bool,
    pub beats: Beats,
    pub timestamp: Duration,
}

impl Default for StartStopState {
    fn default() -> Self {
        Self {
            is_playing: false,
            beats: Beats { value: 0i64 },
            timestamp: Duration::zero(),
        }
    }
}

impl Encode for StartStopState {
    fn encode_to(
        &self,
        out: &mut Vec<u8>,
    ) -> core::result::Result<(), crate::encoding::EncodeError> {
        self.is_playing.encode_to(out)?;
        self.beats.encode_to(out)?;
        super::micros(self.timestamp).encode_to(out)?;
        Ok(())
    }
    fn encoded_size(&self) -> usize {
        self.is_playing.encoded_size() + self.beats.encoded_size() + 8
    }
}

impl Decode for StartStopState {
    fn decode_from(bytes: &[u8]) -> core::result::Result<(Self, usize), encoding::DecodeError> {
        let (is_playing, n1) = bool::decode_from(bytes)?;
        let (beats, n2) = Beats::decode_from(&bytes[n1..])?;
        let (timestamp, n3) = i64::decode_from(&bytes[n1 + n2..])?;
        Ok((
            Self {
                is_playing,
                beats,
                timestamp: Duration::microseconds(timestamp),
            },
            n1 + n2 + n3,
        ))
    }
}

impl StartStopState {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoded = START_STOP_STATE_HEADER.encode()?;
        encoded.append(&mut encoding::encode_to_vec(self)?);
        Ok(encoded)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClientStartStopState {
    pub is_playing: bool,
    pub time: Duration,
    /// Local capture/observation ordering, not the advertised logical wire clock.
    /// Received updates are stamped when observed locally; clock-map refreshes
    /// preserve this watermark rather than copying a remote future timestamp.
    pub timestamp: Duration,
}

impl Default for ClientStartStopState {
    fn default() -> Self {
        Self {
            is_playing: false,
            time: Duration::zero(),
            timestamp: Duration::zero(),
        }
    }
}

pub const ARRANGEMENT_TIMELINE_HEADER_KEY: u32 = u32::from_be_bytes(*b"artl");
pub const ARRANGEMENT_TIMELINE_SIZE: u32 = 24;
pub const ARRANGEMENT_TIMELINE_HEADER: PayloadEntryHeader = PayloadEntryHeader {
    key: ARRANGEMENT_TIMELINE_HEADER_KEY,
    size: ARRANGEMENT_TIMELINE_SIZE,
};

/// Shared arrangement origin and launch position in the session's beat domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArrangementTimeline {
    pub beat_origin: Beats,
    pub launch_beats: Beats,
    /// Ordering timestamp in session (ghost) time.
    pub timestamp: Duration,
}

impl Encode for ArrangementTimeline {
    fn encode_to(&self, out: &mut Vec<u8>) -> core::result::Result<(), encoding::EncodeError> {
        self.beat_origin.encode_to(out)?;
        self.launch_beats.encode_to(out)?;
        super::micros(self.timestamp).encode_to(out)
    }

    fn encoded_size(&self) -> usize {
        ARRANGEMENT_TIMELINE_SIZE as usize
    }
}

impl Decode for ArrangementTimeline {
    fn decode_from(bytes: &[u8]) -> core::result::Result<(Self, usize), encoding::DecodeError> {
        let (beat_origin, origin_size) = Beats::decode_from(bytes)?;
        let (launch_beats, launch_size) = Beats::decode_from(&bytes[origin_size..])?;
        let (timestamp, time_size) = i64::decode_from(&bytes[origin_size + launch_size..])?;
        Ok((
            Self {
                beat_origin,
                launch_beats,
                timestamp: Duration::microseconds(timestamp),
            },
            origin_size + launch_size + time_size,
        ))
    }
}

impl ArrangementTimeline {
    /// Encodes the complete `artl` entry, including its type and size header.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut bytes = ARRANGEMENT_TIMELINE_HEADER.encode()?;
        self.encode_to(&mut bytes)?;
        Ok(bytes)
    }
}

/// Client arrangement origin and launch position in local host time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClientArrangementTimeline {
    pub beat_origin: Beats,
    pub launch_time: Duration,
    pub timestamp: Duration,
}

/// Arrangement position as seen by an application, without a wire revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ApiArrangementTimeline {
    pub beat_origin: Beats,
    pub launch_time: Duration,
}

/// Arrangement carried by an accepted client snapshot. Its generation ties the
/// origin to the timeline in that snapshot, not to an expiring local override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StampedArrangementTimeline {
    pub timeline: ClientArrangementTimeline,
    pub generation: u64,
}

#[cfg(feature = "std")]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
// Low bit is the mode; the remaining bits are the disabled-generation counter.
pub(crate) struct ArrangementSync(pub(crate) u64);

#[cfg(feature = "std")]
impl ArrangementSync {
    pub(crate) fn enabled(self) -> bool {
        self.0 & 1 != 0
    }

    pub(crate) fn with_enabled(self, enabled: bool) -> Self {
        match (self.enabled(), enabled) {
            (false, true) if self.0 < u64::MAX - 1 => Self(self.0 | 1),
            (true, false) => Self(self.0 + 1),
            _ => self,
        }
    }

    pub(crate) fn stamp(self, timeline: ClientArrangementTimeline) -> StampedArrangementTimeline {
        StampedArrangementTimeline {
            timeline,
            generation: self.0 >> 1,
        }
    }

    pub(crate) fn resolve(self, mut state: ClientState) -> ClientState {
        if state
            .arrangement_timeline
            .is_some_and(|arrangement| !self.enabled() || arrangement.generation != self.0 >> 1)
        {
            state.fold_arrangement();
        }
        state
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ControllerClientState {
    pub state: ClientState,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SessionState {
    pub timeline: Timeline,
    pub start_stop_state: StartStopState,
    pub arrangement_timeline: Option<ArrangementTimeline>,
    pub ghost_x_form: GhostXForm,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClientState {
    pub timeline: Timeline,
    /// The session that `timeline` was captured from. Used to detect when the
    /// local peer has joined a new session even if the timeline value itself
    /// happens to be numerically unchanged.
    ///
    /// `SessionId` lives in the `std`-only `sessions` module, so this field
    /// is only present when the `std` feature is enabled; `no_std` builds
    /// never construct session-tracked client state.
    #[cfg(feature = "std")]
    pub timeline_session_id: super::sessions::SessionId,
    pub start_stop_state: ClientStartStopState,
    pub arrangement_timeline: Option<StampedArrangementTimeline>,
}

#[cfg(feature = "std")]
impl ClientState {
    pub(crate) fn fold_arrangement(&mut self) {
        if let Some(arrangement) = self.arrangement_timeline.take() {
            self.timeline.beat_origin =
                self.timeline.beat_origin - arrangement.timeline.beat_origin;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_boundary_start_stop_timestamp_saturates_at_wire_encoding() {
        for (timestamp, expected) in [(Duration::MAX, i64::MAX), (Duration::MIN, i64::MIN)] {
            let state = StartStopState {
                timestamp,
                ..Default::default()
            };
            let bytes = crate::encoding::encode_to_vec(&state).unwrap();
            let (decoded, _) =
                crate::encoding::decode_from_slice::<StartStopState>(&bytes).unwrap();
            assert_eq!(decoded.timestamp, Duration::microseconds(expected));
        }
    }

    #[test]
    fn start_stop_encoding_saturates_both_wire_time_boundaries() {
        for limit in [i64::MIN, i64::MAX] {
            for delta in [-1, 0, 1] {
                let expected = limit.saturating_add(delta);
                let state = StartStopState {
                    timestamp: Duration::microseconds(limit) + Duration::microseconds(delta),
                    ..StartStopState::default()
                };
                let bytes = crate::encoding::encode_to_vec(&state).unwrap();
                assert_eq!(&bytes[bytes.len() - 8..], &expected.to_be_bytes());
                let (decoded, consumed) = StartStopState::decode_from(&bytes).unwrap();
                assert_eq!(decoded.timestamp, Duration::microseconds(expected));
                assert_eq!(consumed, bytes.len());
                assert_eq!(decoded.is_playing, state.is_playing);
                assert_eq!(decoded.beats, state.beats);
            }
        }
    }

    #[test]
    fn test_key() {
        assert_eq!(START_STOP_STATE_HEADER_KEY, 0x73747374);
        println!("size: {}", START_STOP_STATE_SIZE);
    }

    #[test]
    fn roundtrip() {
        let start_stop_state = StartStopState {
            beats: Beats { value: 123 },
            is_playing: true,
            timestamp: Duration::zero(),
        };

        let encoded = encoding::encode_to_vec(&start_stop_state).unwrap();

        let (decoded, _) = encoding::decode_from_slice::<StartStopState>(&encoded[..]).unwrap();

        assert_eq!(decoded, start_stop_state);
    }

    #[test]
    fn start_stop_state_default_is_not_playing() {
        let sss = StartStopState::default();
        assert!(!sss.is_playing);
        assert_eq!(sss.beats, Beats { value: 0 });
        assert_eq!(sss.timestamp, Duration::zero());
    }

    #[test]
    fn start_stop_state_roundtrip_not_playing() {
        let sss = StartStopState {
            is_playing: false,
            beats: Beats::new(16.0),
            timestamp: Duration::microseconds(5_000_000),
        };
        let encoded = encoding::encode_to_vec(&sss).unwrap();
        let (decoded, _) = encoding::decode_from_slice::<StartStopState>(&encoded).unwrap();
        assert_eq!(decoded, sss);
    }

    #[test]
    fn start_stop_state_playing_transition() {
        let stopped = StartStopState::default();
        assert!(!stopped.is_playing);

        let playing = StartStopState {
            is_playing: true,
            beats: Beats::new(0.0),
            timestamp: Duration::microseconds(1_000_000),
        };
        assert!(playing.is_playing);

        // Simulate stopping again
        let stopped_again = StartStopState {
            is_playing: false,
            beats: playing.beats,
            timestamp: Duration::microseconds(2_000_000),
        };
        assert!(!stopped_again.is_playing);
        assert!(stopped_again.timestamp > playing.timestamp);
    }

    #[test]
    fn start_stop_state_with_header_roundtrip() {
        let sss = StartStopState {
            is_playing: true,
            beats: Beats::new(4.0),
            timestamp: Duration::microseconds(999_999),
        };
        let encoded = sss.encode().unwrap();
        // The encoded data includes the header
        assert!(encoded.len() > START_STOP_STATE_SIZE as usize);
    }

    #[test]
    fn client_start_stop_state_default() {
        let css = ClientStartStopState::default();
        assert!(!css.is_playing);
        assert_eq!(css.time, Duration::zero());
        assert_eq!(css.timestamp, Duration::zero());
    }

    #[test]
    fn session_state_default() {
        let ss = SessionState::default();
        assert_eq!(ss.timeline, Timeline::default());
        assert_eq!(ss.start_stop_state, StartStopState::default());
        assert_eq!(ss.ghost_x_form, GhostXForm::default());
    }

    #[test]
    fn client_state_default() {
        let cs = ClientState::default();
        assert_eq!(cs.timeline, Timeline::default());
        assert_eq!(cs.start_stop_state, ClientStartStopState::default());
    }

    #[test]
    fn controller_client_state_wraps_client_state() {
        let ccs = ControllerClientState::default();
        assert_eq!(ccs.state, ClientState::default());
    }
}
