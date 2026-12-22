use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::spanned;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;

const BY_HAND: &str = "or copy the package folder from another machine and give that folder instead of the name";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Marred {
    Mismatched,
    Overlong { length: u64 },
    Cut { held: u64, length: u64, cause: String },
    Stalled { patience: Duration },
    Slow { patience: Duration, least: u64 },
    Missized { length: u64, said: u64 },
    Encoded { coding: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfetched {
    Unfit(Unfit),
    Stored(Failure),
    Unreached { host: String, cause: String },
    Refused { file: String, status: u16 },
    Astray { file: String, to: String },
    Marred { file: String, how: Marred },
    Cramped { folder: PathBuf, needed: u64, free: u64 },
    Busy { package: String },
    Rootless(String),
}

fn explain(file: &str, how: &Marred, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match how {
        Marred::Mismatched => write!(
            shown,
            "`{file}` arrived with other bytes than the package names, and nothing was put in place: try again, \
             {BY_HAND}"
        ),
        Marred::Overlong { length } => write!(
            shown,
            "the server sent more than the {length} bytes of `{file}` and was cut off: try again, {BY_HAND}"
        ),
        Marred::Cut { held, length, cause } => write!(
            shown,
            "the connection ended after {held} of {length} bytes of `{file}` ({cause}): run the command again to go \
             on from there"
        ),
        Marred::Stalled { patience } => write!(
            shown,
            "the server sent nothing of `{file}` for {}: run the command again to go on from where it stopped",
            spanned(*patience)
        ),
        Marred::Missized { length, said } => write!(
            shown,
            "the server offered {said} bytes as `{file}`, which has {length}, and nothing of it was taken: try again \
             later, {BY_HAND}"
        ),
        Marred::Encoded { coding } => write!(
            shown,
            "the server sent `{file}` packed as `{coding}`, which was not asked for, and nothing of it was taken: try \
             again later, {BY_HAND}"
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
            Self::Stored(failure) => write!(shown, "{failure}"),
            Self::Unreached { host, cause } => {
                write!(shown, "{host} could not be reached ({cause}): connect this machine to the network, {BY_HAND}")
            }
            Self::Refused { file, status } => {
                write!(shown, "the server answered {status} for `{file}`: try again later, {BY_HAND}")
            }
            Self::Astray { file, to } => write!(
                shown,
                "`{file}` was sent on to `{to}`, which is no HTTPS address or one move too many: try again later, \
                 {BY_HAND}"
            ),
            Self::Cramped { folder, needed, free } => write!(
                shown,
                "the package needs {needed} bytes more and {} has {free} free: make room, then run the command again",
                folder.display()
            ),
            Self::Busy { package } => write!(
                shown,
                "another sift is fetching the package {package} right now: wait for it, then run the command again"
            ),
            Self::Rootless(why) => write!(shown, "{why}"),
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

impl From<Unfit> for Unfetched {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
    }
}
