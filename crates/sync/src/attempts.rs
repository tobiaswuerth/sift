use std::collections::BTreeMap;

use sift_convert::{ConvertFault, TurnEnd, Unfolding};

const MOST_TRIES: usize = 2;
const MOST_OVERTAKEN: usize = 64;

#[derive(Default)]
pub(crate) struct LongRead {
    pub(crate) unfolding: Unfolding,
    pub(crate) left_out: Vec<ConvertFault>,
    pub(crate) refused: BTreeMap<String, String>,
    pub(crate) turns: u64,
    pub(crate) given: u64,
}

impl LongRead {
    pub(crate) fn ended_at(&self, name: &str) -> bool {
        self.left_out.iter().any(|fault| matches!(fault, ConvertFault::Inside { path, .. } if path == name))
    }
}

pub(crate) fn turned(
    read: &mut LongRead,
    ask: impl Fn(&mut Unfolding) -> Result<TurnEnd, ConvertFault>,
) -> Result<TurnEnd, ConvertFault> {
    let (mut tries, mut overtaken) = (MOST_TRIES, MOST_OVERTAKEN);
    loop {
        let fault = match ask(&mut read.unfolding) {
            Ok(end) => return Ok(end),
            Err(fault) => fault,
        };
        if read.unfolding.leaves_out(&fault) {
            read.left_out.push(fault);
            continue;
        }
        match fault {
            ConvertFault::Untaken(_) => overtaken = overtaken.saturating_sub(1),
            ConvertFault::Ended(_) | ConvertFault::Late(_) | ConvertFault::Unreachable(_) => {
                tries = tries.saturating_sub(1);
            }
            ConvertFault::Refused(_) | ConvertFault::Changed(_) | ConvertFault::Inside { .. } => tries = 0,
        }
        if tries == 0 || overtaken == 0 {
            return Err(fault);
        }
    }
}
