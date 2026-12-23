use std::error::Error;
use std::io;
use std::iter::successors;

use sift_tls::mistrust::Mistrust;

#[derive(Debug)]
pub enum Unanswered {
    Unreached(io::Error),
    Ungreeted(Mistrust),
    Unwritten(String),
    Hushed(String),
    Late(String),
    Gone(String),
    Foreign(String),
    Overlong(String),
}

pub(crate) fn told(error: &hyper::Error) -> String {
    let causes = successors(error.source(), |cause| (*cause).source());
    causes.fold(error.to_string(), |said, cause| format!("{said}: {cause}"))
}

fn cut(error: &hyper::Error) -> bool {
    let cause = error.source().and_then(<dyn Error>::downcast_ref::<io::Error>);
    cause.is_some_and(|cause| !matches!(cause.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData))
}

pub(crate) fn unanswered(error: &hyper::Error) -> Unanswered {
    let said = told(error);
    if cut(error) || error.is_closed() || error.is_incomplete_message() || error.is_canceled() {
        Unanswered::Gone(said)
    } else {
        Unanswered::Foreign(said)
    }
}

pub(crate) fn unread(error: &(dyn Error + Send + Sync + 'static)) -> Unanswered {
    error.downcast_ref::<hyper::Error>().map_or_else(|| Unanswered::Overlong(error.to_string()), unanswered)
}
