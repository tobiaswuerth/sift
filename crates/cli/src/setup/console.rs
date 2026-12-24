use std::fmt::Display;
use std::io::{BufRead, Read, Write};

use sift_core::num::wide;
use sift_engine::fault::Fault;
use sift_serve::wire::setup::{SetupStep, led};

const MOST_TYPED: u64 = 4 << 10;
const PARTS: u32 = 4;
const ENDED: &str = "the input ended before every question was answered, and nothing was changed: run `sift setup` \
                     again, or give the answers as flags, which `sift setup --help` lists";
const WELCOME: &str = "sift setup\n\nTwo things to settle, then sift gets this machine ready.";

pub struct Console<'a> {
    pub input: &'a mut dyn BufRead,
    pub said: &'a mut dyn Write,
    pub told: &'a mut dyn Write,
    pub attended: bool,
    pub invoked: &'a str,
}

fn unwritten(error: impl Display) -> Fault {
    Fault::Failed(format!("what setup has to say could not be written: {error}"))
}

fn unread(error: impl Display) -> Fault {
    Fault::Refused(format!("the answer could not be read, and nothing was changed: {error}"))
}

impl Console<'_> {
    pub fn open(&mut self) -> Result<(), Fault> {
        if self.attended { self.say(WELCOME) } else { Ok(()) }
    }

    pub(crate) fn title(&mut self, step: u32, text: &str) -> Result<(), Fault> {
        self.say(&format!("\n{step} of {PARTS}  {text}"))
    }

    pub(crate) fn say(&mut self, text: &str) -> Result<(), Fault> {
        writeln!(self.said, "{}", led(text, self.invoked)).map_err(unwritten)
    }

    pub(crate) fn tell(&mut self, step: &SetupStep<'_>) -> Result<(), Fault> {
        writeln!(self.told, "{}", step.line(self.invoked)).and_then(|()| self.told.flush()).map_err(unwritten)
    }

    pub(crate) fn ask(&mut self, question: &str, usual: &str) -> Result<String, Fault> {
        write!(self.said, "{question} [{usual}]: ").and_then(|()| self.said.flush()).map_err(unwritten)?;
        let mut line = Vec::new();
        (&mut *self.input).take(MOST_TYPED).read_until(b'\n', &mut line).map_err(unread)?;
        if line.is_empty() {
            return Err(Fault::Refused(ENDED.to_owned()));
        }
        if wide(line.len()) == MOST_TYPED && !line.ends_with(b"\n") {
            return Err(unread(format!("it is longer than {MOST_TYPED} bytes")));
        }
        let answer = String::from_utf8(line).map_err(unread)?;
        let answer = answer.trim().trim_matches('"');
        Ok(if answer.is_empty() { usual } else { answer }.to_owned())
    }
}
