use std::error::Error;
use std::io::Write;

use sift_serve::wire::setup::{ADVISED, HOMED};

use crate::home::PLAIN;
use crate::words::say;

pub struct Outcome {
    pub(crate) text: String,
    pub(crate) whole: bool,
    pub(crate) quoting: bool,
}

impl Outcome {
    pub(crate) const fn whole(text: String) -> Self {
        Self { text, whole: true, quoting: false }
    }
}

fn printed(outcome: Outcome) -> Result<bool, Box<dyn Error>> {
    let Outcome { text, whole, .. } = outcome;
    if !text.is_empty() {
        let mut out = std::io::stdout();
        writeln!(out, "{text}")?;
        out.flush()?;
    }
    Ok(whole)
}

fn advising(result: &Result<Outcome, Box<dyn Error>>) -> bool {
    let unled = |told: &str| told.split(ADVISED).skip(1).any(|call| !call.starts_with(HOMED));
    result.as_ref().map_or_else(|error| unled(&error.to_string()), |outcome| !outcome.quoting && unled(&outcome.text))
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
