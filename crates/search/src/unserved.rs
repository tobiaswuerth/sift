use sift_core::words::clipped;
use sift_encode::WorkerFault;

use crate::answer::Reasons;

const MOST_REFUSAL: usize = 200;
pub(crate) const MEANING_LEFT_OUT: &str = "meaning was left out";
pub(crate) const RANKING_LEFT_OUT: &str = "ranking was left out";

pub(crate) enum Unserved {
    Silent,
    Crowded,
    NotNow(String),
    Refused(String),
}

pub(crate) struct Sayings {
    pub(crate) silent: &'static str,
    pub(crate) crowded: &'static str,
    pub(crate) refused: &'static str,
    pub(crate) left_out: &'static str,
    pub(crate) not_now: &'static str,
}

impl From<WorkerFault> for Unserved {
    fn from(fault: WorkerFault) -> Self {
        match fault {
            WorkerFault::Crowded => Self::Crowded,
            WorkerFault::Refused(reason) => Self::Refused(reason),
            WorkerFault::NotNow(reason) => Self::NotNow(reason),
            WorkerFault::Unreachable(_) | WorkerFault::Ended(_) | WorkerFault::Lost(_) => Self::Silent,
        }
    }
}

fn in_line(reason: &str) -> String {
    reason.chars().map(|sign| if sign.is_control() { ' ' } else { sign }).collect()
}

impl Unserved {
    pub(crate) fn told(&self, sayings: &Sayings, reasons: Reasons) -> String {
        match (self, reasons) {
            (Self::Silent, _) => sayings.silent.to_owned(),
            (Self::Crowded, _) => sayings.crowded.to_owned(),
            (Self::Refused(reason), Reasons::Told) => {
                format!("{} ({})", sayings.refused, clipped(&in_line(reason), MOST_REFUSAL))
            }
            (Self::NotNow(reason), Reasons::Told) => format!("{}: {}", sayings.left_out, in_line(reason)),
            (Self::NotNow(_), Reasons::Withheld) => sayings.not_now.to_owned(),
            (Self::Refused(_), Reasons::Withheld) => sayings.refused.to_owned(),
        }
    }
}

fn reason_of<'a>(note: Option<&'a str>, left_out: &str) -> Option<&'a str> {
    note?.strip_prefix(left_out)?.strip_prefix(": ")
}

pub(crate) fn both_left_out(meaning: Option<String>, ranking: Option<String>) -> Vec<String> {
    let (unmeant, unranked) =
        (reason_of(meaning.as_deref(), MEANING_LEFT_OUT), reason_of(ranking.as_deref(), RANKING_LEFT_OUT));
    let shared = unmeant.filter(|reason| unranked == Some(*reason));
    let shared = shared.map(|reason| vec![format!("meaning and ranking were left out: {reason}")]);
    shared.unwrap_or_else(|| meaning.into_iter().chain(ranking).collect())
}
