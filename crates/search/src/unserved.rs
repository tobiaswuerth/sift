use sift_core::words::clipped;
use sift_encode::WorkerFault;

use crate::answer::Reasons;

const MOST_REFUSAL: usize = 200;

pub(crate) enum Unserved {
    Silent,
    Crowded,
    Refused(String),
}

pub(crate) struct Sayings {
    pub(crate) silent: &'static str,
    pub(crate) crowded: &'static str,
    pub(crate) refused: &'static str,
}

impl From<WorkerFault> for Unserved {
    fn from(fault: WorkerFault) -> Self {
        match fault {
            WorkerFault::Crowded => Self::Crowded,
            WorkerFault::Refused(reason) => Self::Refused(reason),
            WorkerFault::Unreachable(_) | WorkerFault::Ended(_) => Self::Silent,
        }
    }
}

impl Unserved {
    pub(crate) fn told(&self, sayings: &Sayings, reasons: Reasons) -> String {
        match (self, reasons) {
            (Self::Silent, _) => sayings.silent.to_owned(),
            (Self::Crowded, _) => sayings.crowded.to_owned(),
            (Self::Refused(reason), Reasons::Told) => {
                let line: String = reason.chars().map(|sign| if sign.is_control() { ' ' } else { sign }).collect();
                format!("{} ({})", sayings.refused, clipped(&line, MOST_REFUSAL))
            }
            (Self::Refused(_), Reasons::Withheld) => sayings.refused.to_owned(),
        }
    }
}
