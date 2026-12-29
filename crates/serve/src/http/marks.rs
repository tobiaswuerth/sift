use std::net::IpAddr;
use std::time::Duration;

use sift_engine::door::Door;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Outgoing, Patience, responded};
use sift_reach::unanswered::Unanswered;

use crate::wire::marks::{MARK_PATH, shows};

const MOST_MARK: usize = 1 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Whose {
    Own,
    Another,
    Nobody,
}

pub(crate) fn whose(dialer: &Dialer, door: &Door, within: Duration) -> Whose {
    let Some(mark) = &door.mark else { return Whose::Another };
    let address = door.address.as_str();
    let asked = Outgoing { address, host: address, path: MARK_PATH, headers: &[], posted: None };
    let patience = Patience { reach: within, greeting: within, answer: within };
    let answered = responded(dialer, &asked, patience, &|_: IpAddr| Ok(None));
    match answered.and_then(|answered| answered.whole(MOST_MARK)) {
        Ok(body) if shows(&body, mark) => Whose::Own,
        Ok(_) | Err(Unanswered::Foreign(_) | Unanswered::Overlong(_) | Unanswered::Ungreeted(_)) => Whose::Another,
        Err(
            Unanswered::Unreached(_)
            | Unanswered::Gone(_)
            | Unanswered::Late
            | Unanswered::Silent
            | Unanswered::Withdrawn
            | Unanswered::Hushed
            | Unanswered::Unwritten(_),
        ) => Whose::Nobody,
    }
}
