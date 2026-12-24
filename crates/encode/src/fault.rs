use std::fmt;
use std::time::Duration;

use sift_core::time::spanned;

pub const CROWDED: &str = "the model worker has too many calls waiting: try again when it has answered some";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerFault {
    Unreachable(String),
    Ended(String),
    Late(Duration),
    Crowded,
    Refused(String),
}

impl fmt::Display for WorkerFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) | Self::Ended(reason) | Self::Refused(reason) => shown.write_str(reason),
            Self::Crowded => shown.write_str(CROWDED),
            Self::Late(waited) => write!(shown, "the model worker did not answer within {}", spanned(*waited)),
        }
    }
}

impl std::error::Error for WorkerFault {}
