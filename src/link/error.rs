#[cfg(feature = "std")]
use thiserror::Error;

use crate::encoding;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "std", derive(Error))]
pub enum CommitError {
    #[cfg_attr(feature = "std", error("session timeline origin exhausted"))]
    TimelineOriginExhausted,
    #[cfg_attr(feature = "std", error("start/stop wire timestamp exhausted"))]
    StartStopTimestampExhausted,
    #[cfg_attr(feature = "std", error("arrangement wire timestamp exhausted"))]
    ArrangementTimestampExhausted,
    #[cfg_attr(
        feature = "std",
        error("client edit is stale or its captured session was replaced")
    )]
    StaleClientState,
}

#[cfg(not(feature = "std"))]
impl core::fmt::Display for CommitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::TimelineOriginExhausted => "session timeline origin exhausted",
            Self::StartStopTimestampExhausted => "start/stop wire timestamp exhausted",
            Self::ArrangementTimestampExhausted => "arrangement wire timestamp exhausted",
            Self::StaleClientState => "client edit is stale or its captured session was replaced",
        })
    }
}

#[derive(Debug)]
#[cfg_attr(feature = "std", derive(Error))]
pub enum Error {
    #[cfg_attr(feature = "std", error("encoding error: {0}"))]
    Encoding(#[cfg_attr(feature = "std", from)] encoding::EncodeError),
    #[cfg_attr(feature = "std", error("decoding error: {0}"))]
    Decoding(#[cfg_attr(feature = "std", from)] encoding::DecodeError),
    /// A value violates the Link wire protocol during decoding or encoding.
    /// This includes malformed received data and locally supplied state that
    /// cannot be encoded, such as a time outside signed 64-bit microseconds.
    #[cfg_attr(feature = "std", error("protocol error: {0}"))]
    Protocol(&'static str),
}

#[cfg(not(feature = "std"))]
impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Encoding(e) => write!(f, "encoding error: {}", e),
            Error::Decoding(e) => write!(f, "decoding error: {}", e),
            Error::Protocol(e) => write!(f, "protocol error: {}", e),
        }
    }
}

#[cfg(not(feature = "std"))]
impl From<encoding::EncodeError> for Error {
    fn from(e: encoding::EncodeError) -> Self {
        Error::Encoding(e)
    }
}

#[cfg(not(feature = "std"))]
impl From<encoding::DecodeError> for Error {
    fn from(e: encoding::DecodeError) -> Self {
        Error::Decoding(e)
    }
}
