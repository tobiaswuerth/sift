use std::fmt;
use std::time::Duration;

use sift_core::time::spanned;

pub const FILE_CHANGED: &str = "changed while it was read: sync again";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConvertFault {
    Unreachable(String),
    Ended(String),
    Refused(String),
    Late(Duration),
}

impl ConvertFault {
    #[must_use]
    pub const fn ends_worker(&self) -> bool {
        matches!(self, Self::Ended(_) | Self::Late(_))
    }
}

impl fmt::Display for ConvertFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) | Self::Ended(reason) | Self::Refused(reason) => shown.write_str(reason),
            Self::Late(waited) => write!(shown, "the convert worker did not answer within {}", spanned(*waited)),
        }
    }
}

impl std::error::Error for ConvertFault {}

pub(crate) const LOCKED: &str = "is protected by a password: save it without one";
