use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use sift_core::num::far;
use sift_core::time::spanned;
use sift_proto::message::SkippedFile;
use sift_proto::readout::MOST_READ_NAME;
use sift_sched::pool::broke;

pub const FILE_CHANGED: &str = "changed while it was read: sync again";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConvertFault {
    Unreachable(String),
    Ended(String),
    Refused(String),
    Late(Duration),
    Untaken(String),
    Inside { path: String, others: usize, fault: Box<Self> },
}

impl ConvertFault {
    #[must_use]
    pub const fn ends_worker(&self) -> bool {
        matches!(self, Self::Ended(_) | Self::Late(_) | Self::Untaken(_) | Self::Inside { .. })
    }

    #[must_use]
    pub fn skipping(&self) -> Option<SkippedFile> {
        let Self::Inside { path, fault, .. } = self else { return None };
        Some(SkippedFile { path: path.clone(), reason: brief(&fault.to_string()) })
    }

    #[must_use]
    pub fn root(&self) -> &Self {
        if let Self::Inside { fault, .. } = self { fault } else { self }
    }

    pub(crate) fn inside(self, path: String, others: usize) -> Self {
        if path.is_empty() || !self.ends_worker() { self } else { Self::Inside { path, others, fault: Box::new(self) } }
    }
}

impl fmt::Display for ConvertFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) | Self::Ended(reason) | Self::Refused(reason) | Self::Untaken(reason) => {
                shown.write_str(reason)
            }
            Self::Late(waited) => {
                write!(shown, "the convert worker did not answer within {}: it is ended", spanned(*waited))
            }
            Self::Inside { path, others, fault } => {
                write!(shown, "holds `{path}`, which stops the convert worker as {others} other files in it did, ")?;
                write!(shown, "and no more are left out ({fault}): unpack it")
            }
        }
    }
}

impl std::error::Error for ConvertFault {}

const CUT_REASON: &str = "…";
const BROKE: &str = "the reader broke on this file and left it out";
pub(crate) const LOCKED: &str = "is protected by a password: save it without one";

pub(crate) fn guarded<T>(work: impl FnOnce() -> Result<T, ConvertFault>) -> Result<T, ConvertFault> {
    let done = catch_unwind(AssertUnwindSafe(work));
    done.unwrap_or_else(|payload| Err(ConvertFault::Refused(format!("{BROKE}: {}", broke(payload.as_ref())))))
}

pub(crate) fn brief(reason: &str) -> String {
    let most = far(MOST_READ_NAME);
    if reason.len() <= most {
        return reason.to_owned();
    }
    let kept = reason.get(..reason.floor_char_boundary(most.saturating_sub(CUT_REASON.len()))).unwrap_or_default();
    format!("{kept}{CUT_REASON}")
}
