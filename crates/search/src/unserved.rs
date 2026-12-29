use sift_core::words::clipped;
use sift_encode::WorkerFault;

use crate::answer::Reasons;

const MOST_REFUSAL: usize = 200;
const MEANING_LEFT_OUT: &str = "meaning was left out";
const RANKING_LEFT_OUT: &str = "ranking was left out";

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
    pub(crate) not_now: &'static str,
}

pub(crate) enum Note {
    LeftOut(String),
    Said(String),
}

impl Note {
    fn told(self, left_out: &str) -> String {
        match self {
            Self::LeftOut(why) => format!("{left_out}: {why}"),
            Self::Said(said) => said,
        }
    }
}

impl From<WorkerFault> for Unserved {
    fn from(fault: WorkerFault) -> Self {
        match fault {
            WorkerFault::Crowded => Self::Crowded,
            WorkerFault::Refused(reason) => Self::Refused(reason),
            WorkerFault::NotNow(reason) => Self::NotNow(reason),
            WorkerFault::Unreachable(_) | WorkerFault::Unserved(_) | WorkerFault::Ended(_) | WorkerFault::Lost(_) => {
                Self::Silent
            }
        }
    }
}

fn in_line(reason: &str) -> String {
    reason.chars().map(|sign| if sign.is_control() { ' ' } else { sign }).collect()
}

impl Unserved {
    pub(crate) fn told(&self, sayings: &Sayings, reasons: Reasons) -> Note {
        let said = match (self, reasons) {
            (Self::NotNow(reason), Reasons::Told) => return Note::LeftOut(in_line(reason)),
            (Self::Silent, _) => sayings.silent.to_owned(),
            (Self::Crowded, _) => sayings.crowded.to_owned(),
            (Self::Refused(reason), Reasons::Told) => {
                format!("{} ({})", sayings.refused, clipped(&in_line(reason), MOST_REFUSAL))
            }
            (Self::NotNow(_), Reasons::Withheld) => sayings.not_now.to_owned(),
            (Self::Refused(_), Reasons::Withheld) => sayings.refused.to_owned(),
        };
        Note::Said(said)
    }
}

pub(crate) fn both_left_out(meaning: Option<Note>, ranking: Option<Note>) -> Vec<String> {
    match (meaning, ranking) {
        (Some(Note::LeftOut(unmeant)), Some(Note::LeftOut(unranked))) if unmeant == unranked => {
            vec![format!("meaning and ranking were left out: {unmeant}")]
        }
        (unmeant, unranked) => {
            let unmeant = unmeant.map(|note| note.told(MEANING_LEFT_OUT));
            unmeant.into_iter().chain(unranked.map(|note| note.told(RANKING_LEFT_OUT))).collect()
        }
    }
}
