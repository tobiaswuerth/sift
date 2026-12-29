use std::fmt;

use sift_encode::WorkerFault;
use sift_model::unfit::Unfit;
use sift_search::refusal::Refusal;
use sift_store::failure::Failure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Misasked(String),
    Refused(String),
    Failed(String),
    Unreachable(String),
}

impl Fault {
    pub fn refused(reason: impl fmt::Display) -> Self {
        Self::Refused(reason.to_string())
    }

    pub fn failed(reason: impl fmt::Display) -> Self {
        Self::Failed(reason.to_string())
    }

    #[must_use]
    pub fn at(self, place: impl fmt::Display) -> Self {
        self.retold(|reason| format!("{place}: {reason}"))
    }

    #[must_use]
    pub fn advised(self, advice: impl fmt::Display) -> Self {
        self.retold(|reason| format!("{reason}; {advice}"))
    }

    fn retold(self, tell: impl FnOnce(String) -> String) -> Self {
        match self {
            Self::Misasked(reason) => Self::Misasked(tell(reason)),
            Self::Refused(reason) => Self::Refused(tell(reason)),
            Self::Failed(reason) => Self::Failed(tell(reason)),
            Self::Unreachable(reason) => Self::Unreachable(tell(reason)),
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Misasked(reason) | Self::Refused(reason) | Self::Failed(reason) | Self::Unreachable(reason)) = self;
        shown.write_str(reason)
    }
}

impl std::error::Error for Fault {}

impl From<Failure> for Fault {
    fn from(failure: Failure) -> Self {
        if matches!(failure, Failure::Refused { .. }) {
            Self::Refused(failure.to_string())
        } else {
            Self::Failed(failure.to_string())
        }
    }
}

impl From<WorkerFault> for Fault {
    fn from(fault: WorkerFault) -> Self {
        match fault {
            WorkerFault::Unreachable(reason) | WorkerFault::Unserved(reason) => Self::Unreachable(reason),
            fault @ (WorkerFault::Ended(_)
            | WorkerFault::Crowded
            | WorkerFault::NotNow(_)
            | WorkerFault::Lost(_)
            | WorkerFault::Refused(_)) => Self::failed(fault),
        }
    }
}

impl From<Refusal> for Fault {
    fn from(refusal: Refusal) -> Self {
        let told = refusal.to_string();
        if matches!(refusal, Refusal::Unread { .. }) {
            return Self::Refused(told);
        }
        match refusal.store() {
            Some(Failure::Refused { .. }) => Self::Refused(told),
            Some(_) => Self::Failed(told),
            None => Self::Misasked(told),
        }
    }
}

impl From<Unfit> for Fault {
    fn from(unfit: Unfit) -> Self {
        Self::Refused(unfit.to_string())
    }
}
