use std::mem;

use chrono::Duration;
use tracing::{debug, warn};

use crate::{
    discovery::peers::PeerState,
    encoding::{self, Decode},
    link::{
        audio_endpoint::{
            AudioEndpointV4, AUDIO_ENDPOINT_V4_HEADER_KEY, AUDIO_ENDPOINT_V4_SIZE,
            AUDIO_ENDPOINT_V6_HEADER_KEY, AUDIO_ENDPOINT_V6_SIZE,
        },
        encoding::{PayloadEntryHeader, PAYLOAD_ENTRY_HEADER_SIZE},
        measurement::{
            MeasurementEndpointV4, MEASUREMENT_ENDPOINT_V4_HEADER_KEY, MEASUREMENT_ENDPOINT_V4_SIZE,
        },
        node::NodeState,
        sessions::{SessionMembership, SESSION_MEMBERSHIP_HEADER_KEY, SESSION_MEMBERSHIP_SIZE},
        state::{
            ArrangementTimeline, StartStopState, ARRANGEMENT_TIMELINE_HEADER_KEY,
            ARRANGEMENT_TIMELINE_SIZE, START_STOP_STATE_HEADER_KEY, START_STOP_STATE_SIZE,
        },
        timeline::{Timeline, TIMELINE_HEADER_KEY, TIMELINE_SIZE},
    },
};

use super::Result;

pub const HOST_TIME_HEADER_KEY: u32 = u32::from_be_bytes(*b"__ht");
pub const HOST_TIME_SIZE: u32 = mem::size_of::<u64>() as u32;
pub const HOST_TIME_HEADER: PayloadEntryHeader = PayloadEntryHeader {
    key: HOST_TIME_HEADER_KEY,
    size: HOST_TIME_SIZE,
};

pub const GHOST_TIME_HEADER_KEY: u32 = u32::from_be_bytes(*b"__gt");
pub const GHOST_TIME_SIZE: u32 = mem::size_of::<u64>() as u32;
pub const GHOST_TIME_HEADER: PayloadEntryHeader = PayloadEntryHeader {
    key: GHOST_TIME_HEADER_KEY,
    size: GHOST_TIME_SIZE,
};

pub const PREV_GHOST_TIME_HEADER_KEY: u32 = u32::from_be_bytes(*b"_pgt");
pub const PREV_GHOST_TIME_SIZE: u32 = mem::size_of::<u64>() as u32;
pub const PREV_GHOST_TIME_HEADER: PayloadEntryHeader = PayloadEntryHeader {
    key: PREV_GHOST_TIME_HEADER_KEY,
    size: PREV_GHOST_TIME_SIZE,
};

#[derive(Default, Debug)]
pub struct Payload {
    pub entries: Vec<PayloadEntry>,
}

impl Payload {
    pub fn size(&self) -> u32 {
        let mut size = 0;
        for entry in &self.entries {
            size += PAYLOAD_ENTRY_HEADER_SIZE as u32 + entry.size();
        }

        size
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoded = Vec::new();

        for entry in &self.entries {
            let mut encoded_entry = entry.encode()?;
            encoded.append(&mut encoded_entry);
        }

        Ok(encoded)
    }
}

impl From<NodeState> for Payload {
    fn from(value: NodeState) -> Self {
        let mut payload = Payload {
            entries: vec![
                PayloadEntry::Timeline(value.timeline),
                PayloadEntry::SessionMembership((value.session_id).into()),
                PayloadEntry::StartStopState(value.start_stop_state),
            ],
        };
        if let Some(arrangement) = value.arrangement_timeline {
            payload
                .entries
                .push(PayloadEntry::ArrangementTimeline(arrangement));
        }
        payload
    }
}

impl From<PeerState> for Payload {
    fn from(value: PeerState) -> Self {
        let mut payload = Payload::from(value.node_state);
        // Only a known endpoint is announced: a peer can't measure against an
        // empty one, and it isn't sent until the responder has an address.
        if value.measurement_endpoint.is_some() {
            payload
                .entries
                .push(PayloadEntry::MeasurementEndpointV4(MeasurementEndpointV4 {
                    endpoint: value.measurement_endpoint,
                }));
        }
        if value.audio_endpoint.is_some() {
            payload
                .entries
                .push(PayloadEntry::AudioEndpointV4(AudioEndpointV4 {
                    endpoint: value.audio_endpoint,
                }));
        }
        payload
    }
}

/// Microseconds for encoding a time, or an error if it's outside the range
/// the wire format (and chrono) can represent.
fn wire_micros(time: Duration) -> Result<i64> {
    time.num_microseconds()
        .ok_or(crate::link::error::Error::Protocol("time out of range"))
}

/// Decode a payload: a run of entries, each a header (key and size) and that
/// many bytes. Received from the network, so every length is checked before
/// it's used: an entry must fit in what's left (with checked arithmetic, so a
/// huge size can't wrap), and a known entry's declared size must be its real
/// size, as upstream requires an entry to consume exactly its declared bytes.
/// Unknown entries (and `aep6`) are skipped by their declared size. Trailing
/// bytes too short for an entry header are ignored, as before.
pub fn decode(payload: &mut Payload, mut data: &[u8]) -> Result<()> {
    use crate::link::error::Error;

    while data.len() >= PAYLOAD_ENTRY_HEADER_SIZE {
        let (header, _) =
            encoding::decode_from_slice::<PayloadEntryHeader>(&data[..PAYLOAD_ENTRY_HEADER_SIZE])?;
        let end = usize::try_from(header.size)
            .ok()
            .and_then(|size| PAYLOAD_ENTRY_HEADER_SIZE.checked_add(size))
            .filter(|&end| end <= data.len())
            .ok_or(Error::Protocol("truncated payload entry"))?;
        let body = &data[PAYLOAD_ENTRY_HEADER_SIZE..end];
        let sized = |expected: u32| {
            if header.size == expected {
                Ok(())
            } else {
                Err(Error::Protocol("payload entry size mismatch"))
            }
        };

        let entry = match header.key {
            HOST_TIME_HEADER_KEY => {
                sized(HOST_TIME_SIZE)?;
                Some(PayloadEntry::HostTime(encoding::decode_from_slice(body)?.0))
            }
            TIMELINE_HEADER_KEY => {
                sized(TIMELINE_SIZE)?;
                Some(PayloadEntry::Timeline(encoding::decode_from_slice(body)?.0))
            }
            SESSION_MEMBERSHIP_HEADER_KEY => {
                sized(SESSION_MEMBERSHIP_SIZE)?;
                Some(PayloadEntry::SessionMembership(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            START_STOP_STATE_HEADER_KEY => {
                sized(START_STOP_STATE_SIZE)?;
                Some(PayloadEntry::StartStopState(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            ARRANGEMENT_TIMELINE_HEADER_KEY => {
                sized(ARRANGEMENT_TIMELINE_SIZE)?;
                Some(PayloadEntry::ArrangementTimeline(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            MEASUREMENT_ENDPOINT_V4_HEADER_KEY => {
                sized(MEASUREMENT_ENDPOINT_V4_SIZE)?;
                Some(PayloadEntry::MeasurementEndpointV4(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            AUDIO_ENDPOINT_V4_HEADER_KEY => {
                sized(AUDIO_ENDPOINT_V4_SIZE)?;
                Some(PayloadEntry::AudioEndpointV4(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            AUDIO_ENDPOINT_V6_HEADER_KEY => {
                // A peer whose audio endpoint is IPv6 announces it as an `aep6`
                // entry (PeerState::toPayload, Ableton/link@5226d02, where the
                // entry for the opposite address family has size zero and is
                // therefore omitted). This crate only tracks IPv4 audio
                // endpoints (see `link::audio_endpoint`), so the `aep6` entry is
                // recognized here and skipped explicitly rather than falling
                // through to the generic "unknown key" branch below, matching
                // the "peers that don't understand this entry skip it" behavior
                // described upstream.
                if header.size != AUDIO_ENDPOINT_V6_SIZE {
                    warn!(
                        "unexpected aep6 payload entry size {}, expected {}",
                        header.size, AUDIO_ENDPOINT_V6_SIZE
                    );
                }
                debug!("skipping unsupported aep6 (IPv6 audio endpoint) payload entry");
                None
            }
            GHOST_TIME_HEADER_KEY => {
                sized(GHOST_TIME_SIZE)?;
                Some(PayloadEntry::GhostTime(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            PREV_GHOST_TIME_HEADER_KEY => {
                sized(PREV_GHOST_TIME_SIZE)?;
                Some(PayloadEntry::PrevGhostTime(
                    encoding::decode_from_slice(body)?.0,
                ))
            }
            key => {
                warn!("unknown payload entry key {:x}", key);
                None
            }
        };
        if let Some(entry) = entry {
            debug!("decoded payload entry {:?}", entry);
            payload.entries.push(entry);
        }
        data = &data[end..];
    }

    Ok(())
}

#[derive(Debug)]
pub enum PayloadEntry {
    HostTime(HostTime),
    GhostTime(GhostTime),
    PrevGhostTime(PrevGhostTime),
    Timeline(Timeline),
    SessionMembership(SessionMembership),
    StartStopState(StartStopState),
    ArrangementTimeline(ArrangementTimeline),
    MeasurementEndpointV4(MeasurementEndpointV4),
    AudioEndpointV4(AudioEndpointV4),
}

impl PayloadEntry {
    pub fn size(&self) -> u32 {
        match self {
            PayloadEntry::HostTime(_) => HOST_TIME_SIZE,
            PayloadEntry::GhostTime(_) => GHOST_TIME_SIZE,
            PayloadEntry::PrevGhostTime(_) => PREV_GHOST_TIME_SIZE,
            PayloadEntry::Timeline(_) => TIMELINE_SIZE,
            PayloadEntry::SessionMembership(_) => SESSION_MEMBERSHIP_SIZE,
            PayloadEntry::StartStopState(_) => START_STOP_STATE_SIZE,
            PayloadEntry::ArrangementTimeline(_) => ARRANGEMENT_TIMELINE_SIZE,
            PayloadEntry::MeasurementEndpointV4(_) => MEASUREMENT_ENDPOINT_V4_SIZE,
            PayloadEntry::AudioEndpointV4(_) => AUDIO_ENDPOINT_V4_SIZE,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        match self {
            PayloadEntry::HostTime(host_time) => host_time.encode(),
            PayloadEntry::GhostTime(ghost_time) => ghost_time.encode(),
            PayloadEntry::PrevGhostTime(prev_ghost_time) => prev_ghost_time.encode(),
            PayloadEntry::Timeline(timeline) => timeline.encode(),
            PayloadEntry::SessionMembership(session_membership) => session_membership.encode(),
            PayloadEntry::StartStopState(start_stop_state) => start_stop_state.encode(),
            PayloadEntry::ArrangementTimeline(arrangement) => arrangement.encode(),
            PayloadEntry::MeasurementEndpointV4(measurement_endpoint_v4) => {
                measurement_endpoint_v4.encode()
            }
            PayloadEntry::AudioEndpointV4(audio_endpoint_v4) => audio_endpoint_v4.encode(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HostTime {
    pub time: Duration,
}

impl HostTime {
    pub fn new(time: Duration) -> Self {
        Self { time }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoded = HOST_TIME_HEADER.encode()?;
        encoded.append(&mut encoding::encode_to_vec(&wire_micros(self.time)?)?);
        Ok(encoded)
    }
}

impl Decode for HostTime {
    fn decode_from(bytes: &[u8]) -> std::result::Result<(Self, usize), encoding::DecodeError> {
        let (time, n) = i64::decode_from(bytes)?;
        Ok((
            Self {
                time: Duration::microseconds(time),
            },
            n,
        ))
    }
}

impl Default for HostTime {
    fn default() -> Self {
        Self {
            time: Duration::zero(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GhostTime {
    pub time: Duration,
}

impl GhostTime {
    pub fn new(time: Duration) -> Self {
        Self { time }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoded = GHOST_TIME_HEADER.encode()?;
        encoded.append(&mut encoding::encode_to_vec(&wire_micros(self.time)?)?);
        Ok(encoded)
    }
}

impl Decode for GhostTime {
    fn decode_from(bytes: &[u8]) -> std::result::Result<(Self, usize), encoding::DecodeError> {
        let (time, n) = i64::decode_from(bytes)?;
        Ok((
            Self {
                time: Duration::microseconds(time),
            },
            n,
        ))
    }
}

#[derive(Debug, Clone)]
pub struct PrevGhostTime {
    pub time: Duration,
}

impl PrevGhostTime {
    pub fn new(time: Duration) -> Self {
        Self { time }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut encoded = PREV_GHOST_TIME_HEADER.encode()?;
        encoded.append(&mut encoding::encode_to_vec(&wire_micros(self.time)?)?);
        Ok(encoded)
    }
}

impl Decode for PrevGhostTime {
    fn decode_from(bytes: &[u8]) -> std::result::Result<(Self, usize), encoding::DecodeError> {
        let (time, n) = i64::decode_from(bytes)?;
        Ok((
            Self {
                time: Duration::microseconds(time),
            },
            n,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{
        beats::Beats,
        node::{NodeId, NodeState},
        sessions::{SessionId, SessionMembership},
        state::StartStopState,
        tempo::Tempo,
        timeline::Timeline,
    };

    #[test]
    fn arrangement_wire_matches_upstream_peer_payloads() {
        // Independently generated by tests/fixtures/arrangement_wire.cpp,
        // compiled against Ableton/link 84320bd and its pre-series 5907ce3.
        const BASE: &str = concat!(
            "746d6c6e00000018000000000007a120000000000016e360ffffffffffffff9c",
            "73657373000000080102030405060708",
            "7374737400000011010000000000225510000000000000012c",
        );
        const ARTL: &str = "6172746c00000018ffffffffffeced3000000000002625a0ffffffffffffffd6";
        const ENDPOINTS: &str = "6d65703400000006c000020151496165703400000006c0000202514a";
        let arrangement = ArrangementTimeline {
            beat_origin: Beats::new(-1.25),
            launch_beats: Beats::new(2.5),
            timestamp: Duration::microseconds(-42),
        };
        assert_eq!(arrangement.encode().unwrap(), hex::decode(ARTL).unwrap());

        for (timeline, artl) in [(None, ""), (Some(arrangement), ARTL)] {
            let peer = PeerState {
                node_state: NodeState {
                    node_id: NodeId([8, 7, 6, 5, 4, 3, 2, 1]),
                    session_id: SessionId(NodeId([1, 2, 3, 4, 5, 6, 7, 8])),
                    timeline: Timeline {
                        tempo: Tempo::new(120.0),
                        beat_origin: Beats::new(1.5),
                        time_origin: Duration::microseconds(-100),
                    },
                    start_stop_state: StartStopState {
                        is_playing: true,
                        beats: Beats::new(2.25),
                        timestamp: Duration::microseconds(300),
                    },
                    arrangement_timeline: timeline,
                },
                measurement_endpoint: Some("192.0.2.1:20809".parse().unwrap()),
                audio_endpoint: Some("192.0.2.2:20810".parse().unwrap()),
            };
            let bytes = hex::decode([BASE, artl, ENDPOINTS].concat()).unwrap();
            let payload = Payload::from(peer.clone());
            assert_eq!(payload.size() as usize, bytes.len());
            assert_eq!(payload.encode().unwrap(), bytes);
            let decoded = crate::discovery::messages::parse_payload(&bytes).unwrap();
            assert_eq!(
                NodeState::from_payload(peer.ident(), &decoded),
                peer.node_state
            );
            assert_eq!(decoded.encode().unwrap(), bytes);
        }

        let mut bytes = hex::decode([BASE, ARTL, ENDPOINTS].concat()).unwrap();
        let start = BASE.len() / 2;
        for cut in start + PAYLOAD_ENTRY_HEADER_SIZE..start + ARTL.len() / 2 {
            assert!(crate::discovery::messages::parse_payload(&bytes[..cut]).is_err());
        }
        bytes[start + 7] = 23;
        assert!(crate::discovery::messages::parse_payload(&bytes).is_err());
        bytes[start..start + 8].copy_from_slice(b"new!\0\0\0\x18");
        let decoded = crate::discovery::messages::parse_payload(&bytes).unwrap();
        assert_eq!(
            decoded.encode().unwrap(),
            hex::decode([BASE, ENDPOINTS].concat()).unwrap()
        );
    }

    #[test]
    fn wide_boundary_all_clock_fields_preserve_direct_encoding_validation() {
        for time in [Duration::MIN, Duration::MAX] {
            for entry in [
                PayloadEntry::HostTime(HostTime::new(time)),
                PayloadEntry::GhostTime(GhostTime::new(time)),
                PayloadEntry::PrevGhostTime(PrevGhostTime::new(time)),
            ] {
                assert!(Payload {
                    entries: vec![entry]
                }
                .encode()
                .is_err());
            }
        }
        for expected in [i64::MIN, i64::MAX] {
            let time = Duration::microseconds(expected);
            let payload = Payload {
                entries: vec![
                    PayloadEntry::HostTime(HostTime::new(time)),
                    PayloadEntry::GhostTime(GhostTime::new(time)),
                    PayloadEntry::PrevGhostTime(PrevGhostTime::new(time)),
                ],
            };
            let bytes = payload.encode().unwrap();
            let decoded = crate::discovery::messages::parse_payload(&bytes).unwrap();
            for entry in decoded.entries {
                let actual = match entry {
                    PayloadEntry::HostTime(v) => v.time,
                    PayloadEntry::GhostTime(v) => v.time,
                    PayloadEntry::PrevGhostTime(v) => v.time,
                    _ => panic!("clock"),
                };
                assert_eq!(actual, time);
            }
        }
    }

    #[test]
    fn peer_state_without_an_endpoint_announces_none() {
        let without = Payload::from(PeerState::default());
        assert!(!without
            .entries
            .iter()
            .any(|e| matches!(e, PayloadEntry::MeasurementEndpointV4(_))));

        let endpoint = std::net::SocketAddrV4::new(std::net::Ipv4Addr::new(10, 0, 0, 5), 4321);
        let with = Payload::from(PeerState {
            measurement_endpoint: Some(endpoint),
            ..PeerState::default()
        });
        assert!(with.entries.iter().any(|e| matches!(
            e,
            PayloadEntry::MeasurementEndpointV4(MeasurementEndpointV4 { endpoint: Some(ep) }) if *ep == endpoint
        )));

        // Encoding an empty endpoint writes 0.0.0.0:0 rather than panicking.
        let bytes =
            crate::encoding::encode_to_vec(&MeasurementEndpointV4 { endpoint: None }).unwrap();
        assert_eq!(bytes, vec![0; 6]);
        let (decoded, consumed) =
            crate::encoding::decode_from_slice::<MeasurementEndpointV4>(&bytes).unwrap();
        assert_eq!(decoded.endpoint, None);
        assert_eq!(consumed, bytes.len());
        for endpoint in [
            Some(endpoint),
            Some(std::net::SocketAddrV4::new(
                std::net::Ipv4Addr::UNSPECIFIED,
                4321,
            )),
        ] {
            let original = MeasurementEndpointV4 { endpoint };
            let bytes = crate::encoding::encode_to_vec(&original).unwrap();
            assert_eq!(
                crate::encoding::decode_from_slice::<MeasurementEndpointV4>(&bytes)
                    .unwrap()
                    .0,
                original
            );
        }
    }

    fn entry(key: u32, size: u32, body: &[u8]) -> Vec<u8> {
        let mut out = key.to_be_bytes().to_vec();
        out.extend_from_slice(&size.to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    /// Declared entry lengths come from the network: they must fit, can't
    /// wrap, and must match a known entry's size.
    #[test]
    fn decode_checks_declared_entry_lengths() {
        let host_time = 1_000_000i64.to_be_bytes();
        let mut payload = Payload::default();

        // A huge size on an unknown key: an error, not an overflow or a loop.
        let huge = entry(0x7a7a_7a7a, 0xffff_fff8, &[0; 8]);
        assert!(decode(&mut payload, &huge).is_err());
        // The same on `aep6`.
        let huge6 = entry(
            crate::link::audio_endpoint::AUDIO_ENDPOINT_V6_HEADER_KEY,
            0xffff_fff8,
            &[],
        );
        assert!(decode(&mut payload, &huge6).is_err());

        // `__ht` declaring 16 bytes with 8 following: truncated.
        let short = entry(HOST_TIME_HEADER_KEY, 16, &host_time);
        let err = decode(&mut payload, &short).unwrap_err();
        assert!(err.to_string().contains("truncated"), "{}", err);
        // ...and with 16 following: the wrong size for a host time.
        let mut long_body = host_time.to_vec();
        long_body.extend_from_slice(&[0; 8]);
        let long = entry(HOST_TIME_HEADER_KEY, 16, &long_body);
        let err = decode(&mut payload, &long).unwrap_err();
        assert!(err.to_string().contains("size mismatch"), "{}", err);
        assert!(payload.entries.is_empty());

        // An empty unknown entry is skipped, and decoding carries on.
        let mut ok = entry(0x7a7a_7a7a, 0, &[]);
        ok.extend(entry(HOST_TIME_HEADER_KEY, HOST_TIME_SIZE, &host_time));
        decode(&mut payload, &ok).unwrap();
        assert!(matches!(
            payload.entries.as_slice(),
            [PayloadEntry::HostTime(HostTime { time })] if time.num_microseconds() == Some(1_000_000)
        ));
    }

    #[test]
    fn time_entry_encoders_check_both_microsecond_boundaries() {
        for (limit, step) in [(i64::MIN, -1), (i64::MAX, 1)] {
            let boundary = Duration::microseconds(limit);
            for encoded in [
                HostTime::new(boundary).encode(),
                GhostTime::new(boundary).encode(),
                PrevGhostTime::new(boundary).encode(),
            ] {
                assert_eq!(
                    &encoded.unwrap()[PAYLOAD_ENTRY_HEADER_SIZE..],
                    &limit.to_be_bytes()
                );
            }
            let outside = boundary + Duration::microseconds(step);
            for encoded in [
                HostTime::new(outside).encode(),
                GhostTime::new(outside).encode(),
                PrevGhostTime::new(outside).encode(),
            ] {
                assert!(matches!(
                    encoded,
                    Err(crate::link::error::Error::Protocol("time out of range"))
                ));
            }
        }
    }

    #[test]
    fn packet_compatibility_rejects_noncanonical_entry_lengths() {
        use crate::link::error::Error;

        for (key, expected) in [
            (HOST_TIME_HEADER_KEY, HOST_TIME_SIZE),
            (GHOST_TIME_HEADER_KEY, GHOST_TIME_SIZE),
            (PREV_GHOST_TIME_HEADER_KEY, PREV_GHOST_TIME_SIZE),
            (TIMELINE_HEADER_KEY, TIMELINE_SIZE),
            (SESSION_MEMBERSHIP_HEADER_KEY, SESSION_MEMBERSHIP_SIZE),
            (START_STOP_STATE_HEADER_KEY, START_STOP_STATE_SIZE),
            (
                MEASUREMENT_ENDPOINT_V4_HEADER_KEY,
                MEASUREMENT_ENDPOINT_V4_SIZE,
            ),
            (AUDIO_ENDPOINT_V4_HEADER_KEY, AUDIO_ENDPOINT_V4_SIZE),
        ] {
            for (size, available, reason) in [
                (expected - 1, expected - 1, "payload entry size mismatch"),
                (expected + 1, expected + 1, "payload entry size mismatch"),
                (expected, expected - 1, "truncated payload entry"),
            ] {
                let mut bytes = PayloadEntryHeader { key, size }.encode().unwrap();
                bytes.resize(bytes.len() + available as usize, 0);
                assert!(matches!(
                    crate::discovery::messages::parse_payload(&bytes),
                    Err(Error::Protocol(actual)) if actual == reason
                ));
            }
        }
        for key in [u32::from_be_bytes(*b"new!"), AUDIO_ENDPOINT_V6_HEADER_KEY] {
            let bytes = PayloadEntryHeader {
                key,
                size: u32::MAX,
            }
            .encode()
            .unwrap();
            assert!(matches!(
                crate::discovery::messages::parse_payload(&bytes),
                Err(Error::Protocol("truncated payload entry"))
            ));
        }

        let mut bytes = HostTime::new(Duration::microseconds(123)).encode().unwrap();
        bytes.extend(
            PayloadEntryHeader {
                key: HOST_TIME_HEADER_KEY,
                size: HOST_TIME_SIZE + 1,
            }
            .encode()
            .unwrap(),
        );
        bytes.resize(bytes.len() + HOST_TIME_SIZE as usize + 1, 0);
        let mut partial = Payload::default();
        assert!(decode(&mut partial, &bytes).is_err());
        assert!(matches!(
            partial.entries.as_slice(),
            [PayloadEntry::HostTime(HostTime { time })]
                if *time == Duration::microseconds(123)
        ));
        assert!(crate::discovery::messages::parse_payload(&bytes).is_err());
    }

    #[test]
    fn packet_compatibility_preserves_bounded_extensions_and_trailing_fragments() {
        let node = NodeId::from_array([7; 8]);
        let mut payload = Payload::from(NodeState {
            node_id: node,
            session_id: SessionId(node),
            timeline: Timeline {
                tempo: Tempo::new(120.0),
                beat_origin: Beats::new(3.0),
                time_origin: Duration::microseconds(123),
            },
            start_stop_state: StartStopState::default(),
            arrangement_timeline: None,
        });
        payload.entries.extend([
            PayloadEntry::HostTime(HostTime::new(Duration::microseconds(123))),
            PayloadEntry::GhostTime(GhostTime::new(Duration::microseconds(-456))),
            PayloadEntry::PrevGhostTime(PrevGhostTime::new(Duration::microseconds(789))),
            PayloadEntry::MeasurementEndpointV4(MeasurementEndpointV4 {
                endpoint: Some("127.0.0.1:3000".parse().unwrap()),
            }),
            PayloadEntry::AudioEndpointV4(AudioEndpointV4 {
                endpoint: Some("127.0.0.1:3001".parse().unwrap()),
            }),
        ]);
        let canonical = payload.encode().unwrap();
        for (key, size) in [
            (u32::from_be_bytes(*b"new!"), 0),
            (u32::from_be_bytes(*b"new!"), 3),
            (AUDIO_ENDPOINT_V6_HEADER_KEY, AUDIO_ENDPOINT_V6_SIZE),
            (AUDIO_ENDPOINT_V6_HEADER_KEY, 3),
        ] {
            let mut extension = PayloadEntryHeader { key, size }.encode().unwrap();
            extension.resize(extension.len() + size as usize, 0);
            for trailing in 0..PAYLOAD_ENTRY_HEADER_SIZE {
                let mut bytes = extension.clone();
                bytes.extend_from_slice(&canonical);
                bytes.extend_from_slice(&extension);
                bytes.resize(bytes.len() + trailing, 0);
                let decoded = crate::discovery::messages::parse_payload(&bytes).unwrap();
                assert_eq!(decoded.encode().unwrap(), canonical);
            }
        }
    }

    #[test]
    fn decode_classifies_entry_rejections() {
        use crate::link::error::Error;

        for (size, body_len, expected) in [
            (16u32, 8, "truncated payload entry"),
            (16, 16, "payload entry size mismatch"),
            (7, 7, "payload entry size mismatch"),
        ] {
            let mut bytes = HOST_TIME_HEADER_KEY.to_be_bytes().to_vec();
            bytes.extend_from_slice(&size.to_be_bytes());
            bytes.extend_from_slice(&vec![0; body_len]);
            let mut payload = Payload::default();
            assert!(matches!(
                decode(&mut payload, &bytes),
                Err(Error::Protocol(reason)) if reason == expected
            ));
            assert!(payload.entries.is_empty());
        }
        let bytes = HostTime::new(Duration::microseconds(123)).encode().unwrap();
        let mut payload = Payload::default();
        decode(&mut payload, &bytes).unwrap();
        assert!(matches!(
            payload.entries.as_slice(),
            [PayloadEntry::HostTime(HostTime { time })]
                if *time == Duration::microseconds(123)
        ));
    }

    #[test]
    fn host_time_header() {
        assert_eq!(HOST_TIME_HEADER_KEY, 0x5f5f6874, "unexpected byte order");
        assert_eq!(HOST_TIME_SIZE, 8, "unexpected size");
    }

    #[test]
    fn ghost_time_header() {
        assert_eq!(GHOST_TIME_HEADER_KEY, 0x5f5f6774, "unexpected byte order");
        assert_eq!(GHOST_TIME_SIZE, 8, "unexpected size");
    }

    #[test]
    fn prev_ghost_time_header() {
        assert_eq!(
            PREV_GHOST_TIME_HEADER_KEY, 0x5f706774,
            "unexpected byte order"
        );
        assert_eq!(PREV_GHOST_TIME_SIZE, 8, "unexpected size");
    }

    #[test]
    fn roundtrip_timeline_payload() {
        let timeline = Timeline {
            tempo: Tempo::new(120.0),
            beat_origin: Beats::new(4.0),
            time_origin: Duration::microseconds(1_000_000),
        };
        let payload = Payload {
            entries: vec![PayloadEntry::Timeline(timeline)],
        };
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        assert_eq!(decoded_payload.entries.len(), 1);
        if let PayloadEntry::Timeline(tl) = &decoded_payload.entries[0] {
            assert_eq!(tl.tempo.bpm(), 120.0);
            assert_eq!(tl.beat_origin, Beats::new(4.0));
            assert_eq!(tl.time_origin, Duration::microseconds(1_000_000));
        } else {
            panic!("expected Timeline entry");
        }
    }

    #[test]
    fn roundtrip_start_stop_state_payload() {
        let sss = StartStopState {
            is_playing: true,
            beats: Beats::new(8.5),
            timestamp: Duration::microseconds(2_000_000),
        };
        let payload = Payload {
            entries: vec![PayloadEntry::StartStopState(sss)],
        };
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        assert_eq!(decoded_payload.entries.len(), 1);
        if let PayloadEntry::StartStopState(decoded) = &decoded_payload.entries[0] {
            assert!(decoded.is_playing);
            assert_eq!(decoded.beats, Beats::new(8.5));
            assert_eq!(decoded.timestamp, Duration::microseconds(2_000_000));
        } else {
            panic!("expected StartStopState entry");
        }
    }

    #[test]
    fn roundtrip_host_time_payload() {
        let ht = HostTime::new(Duration::microseconds(9_876_543));
        let payload = Payload {
            entries: vec![PayloadEntry::HostTime(ht)],
        };
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        assert_eq!(decoded_payload.entries.len(), 1);
        if let PayloadEntry::HostTime(decoded) = &decoded_payload.entries[0] {
            assert_eq!(decoded.time, Duration::microseconds(9_876_543));
        } else {
            panic!("expected HostTime entry");
        }
    }

    #[test]
    fn roundtrip_ghost_time_payload() {
        let gt = GhostTime::new(Duration::microseconds(1_234_567));
        let payload = Payload {
            entries: vec![PayloadEntry::GhostTime(gt)],
        };
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        assert_eq!(decoded_payload.entries.len(), 1);
        if let PayloadEntry::GhostTime(decoded) = &decoded_payload.entries[0] {
            assert_eq!(decoded.time, Duration::microseconds(1_234_567));
        } else {
            panic!("expected GhostTime entry");
        }
    }

    #[test]
    fn roundtrip_prev_ghost_time_payload() {
        let pgt = PrevGhostTime::new(Duration::microseconds(7_654_321));
        let payload = Payload {
            entries: vec![PayloadEntry::PrevGhostTime(pgt)],
        };
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        assert_eq!(decoded_payload.entries.len(), 1);
        if let PayloadEntry::PrevGhostTime(decoded) = &decoded_payload.entries[0] {
            assert_eq!(decoded.time, Duration::microseconds(7_654_321));
        } else {
            panic!("expected PrevGhostTime entry");
        }
    }

    #[test]
    fn roundtrip_multi_entry_payload() {
        let timeline = Timeline {
            tempo: Tempo::new(140.0),
            beat_origin: Beats::new(1.0),
            time_origin: Duration::microseconds(500_000),
        };
        let sss = StartStopState {
            is_playing: false,
            beats: Beats::new(0.0),
            timestamp: Duration::zero(),
        };
        let session_membership = SessionMembership {
            session_id: SessionId(NodeId::from_array([1, 2, 3, 4, 5, 6, 7, 8])),
        };
        let payload = Payload {
            entries: vec![
                PayloadEntry::Timeline(timeline),
                PayloadEntry::SessionMembership(session_membership),
                PayloadEntry::StartStopState(sss),
            ],
        };
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        assert_eq!(decoded_payload.entries.len(), 3);
        assert!(matches!(
            &decoded_payload.entries[0],
            PayloadEntry::Timeline(_)
        ));
        assert!(matches!(
            &decoded_payload.entries[1],
            PayloadEntry::SessionMembership(_)
        ));
        assert!(matches!(
            &decoded_payload.entries[2],
            PayloadEntry::StartStopState(_)
        ));
    }

    #[test]
    fn roundtrip_node_state_payload() {
        let node_id = NodeId::from_array([10, 20, 30, 40, 50, 60, 70, 80]);
        let session_id = SessionId(NodeId::from_array([1, 2, 3, 4, 5, 6, 7, 8]));
        let node_state = NodeState {
            node_id,
            session_id,
            timeline: Timeline {
                tempo: Tempo::new(100.0),
                beat_origin: Beats::new(2.0),
                time_origin: Duration::microseconds(3_000_000),
            },
            start_stop_state: StartStopState {
                is_playing: true,
                beats: Beats::new(5.0),
                timestamp: Duration::microseconds(4_000_000),
            },
            arrangement_timeline: None,
        };
        let payload = Payload::from(node_state.clone());
        let encoded = payload.encode().unwrap();
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &encoded).unwrap();

        let recovered = NodeState::from_payload(node_id, &decoded_payload);
        assert_eq!(recovered.node_id, node_id);
        assert_eq!(recovered.session_id, session_id);
        assert_eq!(recovered.timeline.tempo.bpm(), 100.0);
        assert!(recovered.start_stop_state.is_playing);
    }

    #[test]
    fn unknown_entry_type_skipped_gracefully() {
        // Build a valid HostTime entry followed by a fake unknown entry, then a GhostTime entry
        let ht = HostTime::new(Duration::microseconds(42));
        let gt = GhostTime::new(Duration::microseconds(99));

        let mut data = Vec::new();
        data.extend_from_slice(&ht.encode().unwrap());

        // Fabricate an unknown entry: key=0xDEADBEEF, size=4, payload=4 zero bytes
        let unknown_header = PayloadEntryHeader {
            key: 0xDEADBEEF,
            size: 4,
        };
        data.extend_from_slice(&unknown_header.encode().unwrap());
        data.extend_from_slice(&[0u8; 4]);

        data.extend_from_slice(&gt.encode().unwrap());

        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &data).unwrap();

        // Should have decoded the HostTime and GhostTime, skipping the unknown entry
        assert_eq!(decoded_payload.entries.len(), 2);
        assert!(matches!(
            &decoded_payload.entries[0],
            PayloadEntry::HostTime(_)
        ));
        assert!(matches!(
            &decoded_payload.entries[1],
            PayloadEntry::GhostTime(_)
        ));
    }

    #[test]
    fn aep6_entry_is_skipped_explicitly() {
        // Upstream (Ableton/link@5226d02, PeerState::toPayload) emits an
        // `aep6` entry for a peer whose audio endpoint is IPv6 (the entry for
        // the other address family has size zero and is omitted). This crate
        // only models IPv4 audio endpoints, so an `aep6` entry from a
        // peer must be recognized by its key and skipped without treating the
        // rest of the payload as corrupt. Build a real payload entry header
        // (key "aep6", size = 16-byte IPv6 address + 2-byte port = 18) followed
        // by 18 zero bytes, sandwiched between two HostTime entries to prove
        // decoding resumes correctly afterwards.
        let ht = HostTime::new(Duration::microseconds(11));
        let gt = GhostTime::new(Duration::microseconds(22));

        let mut data = Vec::new();
        data.extend_from_slice(&ht.encode().unwrap());

        let aep6_header = PayloadEntryHeader {
            key: AUDIO_ENDPOINT_V6_HEADER_KEY,
            size: AUDIO_ENDPOINT_V6_SIZE,
        };
        assert_eq!(
            AUDIO_ENDPOINT_V6_HEADER_KEY, 0x61657036,
            "unexpected byte order"
        );
        assert_eq!(AUDIO_ENDPOINT_V6_SIZE, 18, "unexpected size");
        data.extend_from_slice(&aep6_header.encode().unwrap());
        data.extend_from_slice(&[0u8; AUDIO_ENDPOINT_V6_SIZE as usize]);

        data.extend_from_slice(&gt.encode().unwrap());

        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &data).unwrap();

        assert_eq!(decoded_payload.entries.len(), 2);
        assert!(matches!(
            &decoded_payload.entries[0],
            PayloadEntry::HostTime(_)
        ));
        assert!(matches!(
            &decoded_payload.entries[1],
            PayloadEntry::GhostTime(_)
        ));
    }

    #[test]
    fn aep6_entry_with_unexpected_size_is_skipped_by_declared_size() {
        // The wire framing is authoritative: an `aep6` entry whose declared
        // size differs from the size this crate knows about must still be
        // skipped by the declared size so decoding resumes on the next entry.
        let ht = HostTime::new(Duration::microseconds(33));
        let gt = GhostTime::new(Duration::microseconds(44));

        let unexpected_size = AUDIO_ENDPOINT_V6_SIZE + 4;

        let mut data = Vec::new();
        data.extend_from_slice(&ht.encode().unwrap());

        let aep6_header = PayloadEntryHeader {
            key: AUDIO_ENDPOINT_V6_HEADER_KEY,
            size: unexpected_size,
        };
        data.extend_from_slice(&aep6_header.encode().unwrap());
        data.extend_from_slice(&vec![0u8; unexpected_size as usize]);

        data.extend_from_slice(&gt.encode().unwrap());

        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &data).unwrap();

        assert_eq!(decoded_payload.entries.len(), 2);
        assert!(matches!(
            &decoded_payload.entries[0],
            PayloadEntry::HostTime(_)
        ));
        assert!(matches!(
            &decoded_payload.entries[1],
            PayloadEntry::GhostTime(_)
        ));
    }

    #[test]
    fn empty_payload_decode() {
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &[]).unwrap();
        assert!(decoded_payload.entries.is_empty());
    }

    #[test]
    fn payload_too_short_for_header_is_ok() {
        // Data shorter than PAYLOAD_ENTRY_HEADER_SIZE should just return Ok with no entries
        let mut decoded_payload = Payload::default();
        decode(&mut decoded_payload, &[0u8; 3]).unwrap();
        assert!(decoded_payload.entries.is_empty());
    }

    #[test]
    fn payload_size_matches_encoded_length() {
        let timeline = Timeline {
            tempo: Tempo::new(120.0),
            beat_origin: Beats::new(0.0),
            time_origin: Duration::zero(),
        };
        let payload = Payload {
            entries: vec![PayloadEntry::Timeline(timeline)],
        };
        let encoded = payload.encode().unwrap();
        assert_eq!(payload.size() as usize, encoded.len());
    }

    #[test]
    fn empty_payload_encode() {
        let payload = Payload::default();
        let encoded = payload.encode().unwrap();
        assert!(encoded.is_empty());
        assert_eq!(payload.size(), 0);
    }
}
