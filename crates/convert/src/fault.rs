use std::fmt;
use std::time::Duration;

use sift_core::num::far;
use sift_core::time::spanned;
use sift_proto::readout::MOST_READ_NAME;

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

const CUT_REASON: &str = "…";
pub(crate) const LOCKED: &str = "is protected by a password: save it without one";

pub(crate) fn brief(reason: &str) -> String {
    let most = far(MOST_READ_NAME);
    if reason.len() <= most {
        return reason.to_owned();
    }
    let kept = reason.get(..reason.floor_char_boundary(most.saturating_sub(CUT_REASON.len()))).unwrap_or_default();
    format!("{kept}{CUT_REASON}")
}
