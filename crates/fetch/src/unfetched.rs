use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::spanned;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;

use crate::transport::{Hurdle, Unreached};

const BY_HAND: &str = "or copy the folder from the sift home of a machine that has it to the same place here";
const MOST_TOLD: usize = 256;
const CUT_SHORT: &str = "...";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marred {
    Mismatched,
    Overlong { length: u64 },
    Cut { held: u64, length: u64, cause: String },
    Stalled { patience: Duration },
    Slow { patience: Duration, least: u64 },
    Missized { length: u64, said: u64 },
    Encoded { coding: String },
    Unparted,
    Garbled { cause: String },
    Broken { cause: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfetched {
    Unfit(Unfit),
    Unopened { label: String, unfit: Unfit },
    Stored(Failure),
    Unreached(Unreached),
    Refused { file: String, status: u16 },
    Astray { file: String, to: String },
    Marred { file: String, how: Marred },
    Cramped { folder: PathBuf, needed: u64, free: u64 },
    Busy { label: String },
    Rootless(String),
}

const fn unseen(letter: char) -> bool {
    letter.is_control()
        || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn told(text: &str) -> String {
    let mut letters = text.chars().filter(|letter| !unseen(*letter));
    let mut told: String = letters.by_ref().take(MOST_TOLD).collect();
    if letters.next().is_some() {
        told.push_str(CUT_SHORT);
    }
    told
}

fn name_hurdle(unreached: &Unreached, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    let Unreached { hurdle, host, cause } = unreached;
    let (host, cause) = (told(host), told(cause));
    match hurdle {
        Hurdle::Network => {
            write!(shown, "{host} could not be reached ({cause}): connect this machine to the network, {BY_HAND}")
        }
        Hurdle::Greeting => write!(
            shown,
            "{host} was reached, but no secure connection to it was made ({cause}): check the clock of this machine \
             and any proxy it goes through, {BY_HAND}"
        ),
        Hurdle::Answer => write!(
            shown,
            "{host} was reached, but gave no answer that can be read ({cause}): try again later, {BY_HAND}"
        ),
    }
}

fn explain(file: &str, how: &Marred, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match how {
        Marred::Mismatched => write!(
            shown,
            "`{file}` did not arrive as it was published, and nothing was put in place: try again, {BY_HAND}"
        ),
        Marred::Overlong { length } => write!(
            shown,
            "the server sent more than the {length} bytes of `{file}` and was cut off: try again, {BY_HAND}"
        ),
        Marred::Cut { held, length, cause } => write!(
            shown,
            "the connection ended after {held} of {length} bytes of `{file}` ({}): run the command again to go \
             on from there",
            told(cause)
        ),
        Marred::Stalled { patience } => write!(
            shown,
            "the server sent nothing of `{file}` for {}: run the command again to go on from where it stopped",
            spanned(*patience)
        ),
        Marred::Missized { length, said } => write!(
            shown,
            "the server offered {said} bytes where {length} were expected for `{file}`, and nothing of it was taken: \
             try again later, {BY_HAND}"
        ),
        Marred::Encoded { coding } => write!(
            shown,
            "the server sent `{file}` packed as `{coding}`, which was not asked for, and nothing of it was taken: try \
             again later, {BY_HAND}"
        ),
        Marred::Garbled { cause } => write!(
            shown,
            "`{file}` cannot be unpacked ({}), and nothing was put in place: try again, {BY_HAND}",
            told(cause)
        ),
        Marred::Broken { cause } => {
            write!(shown, "the fetch of `{file}` broke off ({cause}): run the command again to go on from there")
        }
        Marred::Unparted => write!(
            shown,
            "the server sends no part of an archive alone, and nothing of `{file}` was taken: try again later, {BY_HAND}"
        ),
        Marred::Slow { patience, least } => write!(
            shown,
            "the server sent less than {least} bytes of `{file}` in {}: run the command again to go on from where \
             it stopped",
            spanned(*patience)
        ),
    }
}

impl fmt::Display for Unfetched {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unfit(unfit) => write!(shown, "{unfit}"),
            Self::Unopened { label, unfit } => write!(
                shown,
                "`{label}` arrived as it was published, but this version of sift cannot open it: update sift, which \
                 goes on from what came (the reason: {unfit})"
            ),
            Self::Stored(failure) => write!(shown, "{failure}"),
            Self::Unreached(unreached) => name_hurdle(unreached, shown),
            Self::Refused { file, status } => {
                write!(shown, "the server answered {status} for `{file}`: try again later, {BY_HAND}")
            }
            Self::Astray { file, to } => write!(
                shown,
                "`{file}` was sent on to `{}`, which is no HTTPS address or one move too many: try again later, \
                 {BY_HAND}",
                told(to)
            ),
            Self::Cramped { folder, needed, free } => write!(
                shown,
                "the download needs {needed} bytes more and {} has {free} free: make room, then run the command again",
                folder.display()
            ),
            Self::Busy { label } => {
                write!(shown, "another sift is fetching `{label}` right now: wait for it, then run the command again")
            }
            Self::Rootless(why) => write!(shown, "{why}: give this machine trusted certificates, {BY_HAND}"),
            Self::Marred { file, how } => explain(file, how, shown),
        }
    }
}

impl std::error::Error for Unfetched {}

impl From<Failure> for Unfetched {
    fn from(failure: Failure) -> Self {
        Self::Stored(failure)
    }
}

impl From<Unreached> for Unfetched {
    fn from(unreached: Unreached) -> Self {
        Self::Unreached(unreached)
    }
}

impl From<Unfit> for Unfetched {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
    }
}
