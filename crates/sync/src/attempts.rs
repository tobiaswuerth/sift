use sift_convert::ConvertFault;
use sift_core::num::wide;
use sift_proto::message::{MOST_SKIPPED, SkippedFile};
use sift_proto::readout::Readout;

const MOST_TRIES: usize = 2;
const MOST_OVERTAKEN: usize = 64;

pub(crate) struct LastAnswer {
    pub(crate) read: Result<Vec<Readout>, ConvertFault>,
    pub(crate) left_out: Vec<ConvertFault>,
}

pub(crate) fn attempted(ask: impl Fn(&[SkippedFile]) -> Result<Vec<Readout>, ConvertFault>) -> LastAnswer {
    let (mut skipped, mut left_out) = (Vec::new(), Vec::new());
    let (mut tries, mut turns) = (MOST_TRIES, MOST_OVERTAKEN);
    loop {
        let fault = match ask(&skipped) {
            Ok(read) => return LastAnswer { read: Ok(read), left_out },
            Err(fault) => fault,
        };
        if let Some(file) = fault.skipping()
            && wide(skipped.len()) < MOST_SKIPPED
        {
            skipped.push(file);
            left_out.push(fault);
            continue;
        }
        match fault {
            ConvertFault::Untaken(_) => turns = turns.saturating_sub(1),
            ConvertFault::Ended(_) | ConvertFault::Late(_) | ConvertFault::Unreachable(_) => {
                tries = tries.saturating_sub(1);
            }
            ConvertFault::Refused(_) | ConvertFault::Inside { .. } => tries = 0,
        }
        if tries == 0 || turns == 0 {
            return LastAnswer { read: Err(fault), left_out };
        }
    }
}
