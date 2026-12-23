use std::error::Error;
use std::io;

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

pub(crate) fn unanswered(error: &hyper::Error) -> Unanswered {
    let said = error.to_string();
    let cut = error.source().is_some_and(<dyn Error>::is::<io::Error>);
    if cut || error.is_closed() || error.is_incomplete_message() || error.is_canceled() {
        Unanswered::Gone(said)
    } else {
        Unanswered::Foreign(said)
    }
}
