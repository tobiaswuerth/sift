use std::error::Error;
use std::io::Write;

use crate::words::say;

pub struct Outcome {
    pub(crate) text: String,
    pub(crate) whole: bool,
}

impl Outcome {
    pub(crate) const fn whole(text: String) -> Self {
        Self { text, whole: true }
    }
}

fn printed(outcome: Outcome) -> Result<bool, Box<dyn Error>> {
    let Outcome { text, whole } = outcome;
    if !text.is_empty() {
        let mut out = std::io::stdout();
        writeln!(out, "{text}")?;
        out.flush()?;
    }
    Ok(whole)
}

pub fn finish(result: Result<Outcome, Box<dyn Error>>) -> bool {
    result.and_then(printed).unwrap_or_else(|error| {
        say(&error.to_string());
        false
    })
}
