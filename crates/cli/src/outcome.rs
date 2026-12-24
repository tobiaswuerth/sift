use std::error::Error;
use std::io::{ErrorKind, Write};

use sift_serve::wire::setup::{ADVISED, HOMED};

use crate::home::PLAIN;
use crate::words::say;

const UNSEEN_TOKEN: &str = "the token was made, and its text, which is shown once only, could not be written: withdraw it and \
                      make another";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Telling {
    Sifts,
    Quoted,
    Once,
}

pub struct Outcome {
    pub(crate) text: String,
    pub(crate) whole: bool,
    pub(crate) telling: Telling,
}

impl Outcome {
    pub(crate) const fn whole(text: String) -> Self {
        Self { text, whole: true, telling: Telling::Sifts }
    }
}

fn printed(outcome: Outcome) -> Result<bool, Box<dyn Error>> {
    let Outcome { text, whole, telling } = outcome;
    if !text.is_empty() {
        let mut out = std::io::stdout();
        let written = writeln!(out, "{text}").and_then(|()| out.flush());
        if telling == Telling::Once {
            written.map_err(|error| format!("{UNSEEN_TOKEN} ({error})"))?;
        } else {
            written.or_else(|error| if error.kind() == ErrorKind::BrokenPipe { Ok(()) } else { Err(error) })?;
        }
    }
    Ok(whole)
}

fn advising(result: &Result<Outcome, Box<dyn Error>>) -> bool {
    let unled = |told: &str| told.split(ADVISED).skip(1).any(|call| !call.starts_with(HOMED));
    result.as_ref().map_or_else(
        |error| unled(&error.to_string()),
        |outcome| outcome.telling != Telling::Quoted && unled(&outcome.text),
    )
}

pub(crate) fn finish(result: Result<Outcome, Box<dyn Error>>, invoked: &str) -> bool {
    let hinting = invoked != PLAIN && advising(&result);
    let whole = result.and_then(printed).unwrap_or_else(|error| {
        say(&error.to_string());
        false
    });
    if hinting {
        say(&format!("a call for this home begins with `{invoked}`"));
    }
    whole
}
