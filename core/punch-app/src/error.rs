//! Reasons that a page can tell apart. The message is ready to be shown.

use punch_core::devices::reach::CallError;
use punch_core::rendezvous::RendezvousError;
use punch_core::{safety, Failure, FailureKind};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// It cannot be a code: too short, or with characters that no code has.
    InvalidCode,
    WrongCode,
    CancelledCode,
    BusyCode,
    NobodyWaiting,
    OtherLeft,
    /// The server cannot be reached.
    Offline,
    /// A paired device is not reachable.
    NotReachable,
    NotAllowed,
    Busy,
    Declined,
    Removed,
    Lost,
    NoDirectPath,
    OtherIsOlder,
    OtherIsNewer,
    /// The device needs a permission for this first.
    NeedsPermission,
    /// Not for root, Administrator or phones.
    CannotHost,
    /// The question is gone, or was answered.
    TooLate,
    /// Answered faster than anybody can read.
    TooSoon,
    /// What was asked for does not exist (any more).
    Unknown,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Error {
    pub code: Code,
    pub message: String,
}

impl Error {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn unknown() -> Self {
        Self::new(Code::Unknown, "that does not exist any more")
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<anyhow::Error> for Error {
    fn from(error: anyhow::Error) -> Self {
        if let Some(known) = error.downcast_ref::<Error>() {
            return known.clone();
        }
        let code = if let Some(error) = error.downcast_ref::<CallError>() {
            match error {
                CallError::NotReachable => Code::NotReachable,
                CallError::NotAllowed => Code::NotAllowed,
                CallError::Busy => Code::Busy,
                CallError::Declined => Code::Declined,
                CallError::Removed => Code::Removed,
            }
        } else if let Some(error) = error.downcast_ref::<RendezvousError>() {
            match error {
                RendezvousError::NoHost => Code::NobodyWaiting,
                RendezvousError::Busy => Code::BusyCode,
                RendezvousError::WrongCode => Code::WrongCode,
                RendezvousError::TooManyWrongCodes => Code::CancelledCode,
                RendezvousError::PeerLeft => Code::OtherLeft,
                RendezvousError::Server(_) => Code::Other,
            }
        } else if let Some(failure) = error.downcast_ref::<Failure>() {
            match failure.kind {
                FailureKind::Offline => Code::Offline,
                FailureKind::OtherIsOlder => Code::OtherIsOlder,
                FailureKind::OtherIsNewer => Code::OtherIsNewer,
                FailureKind::NoDirectPath => Code::NoDirectPath,
                FailureKind::Lost => Code::Lost,
                FailureKind::Declined => Code::Declined,
                FailureKind::InvalidCode => Code::InvalidCode,
            }
        } else {
            Code::Other
        };
        Self {
            code,
            message: safety::explain(&error),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
