use std::fmt;
use std::time::Duration;

use sift_core::time::spanned;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerFault {
    Unreachable(String),
    Ended(String),
    Late(Duration),
    Refused(String),
}

impl fmt::Display for WorkerFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) | Self::Ended(reason) | Self::Refused(reason) => shown.write_str(reason),
            Self::Late(waited) => write!(shown, "the model worker did not answer within {}", spanned(*waited)),
        }
    }
}

impl std::error::Error for WorkerFault {}
