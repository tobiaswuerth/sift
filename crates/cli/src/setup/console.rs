use std::fmt::Display;
use std::io::{BufRead, Read, Write};
use std::time::Duration;

use sift_core::num::wide;
use sift_engine::fault::Fault;
use sift_fetch::screen::{Paint, Screen};
use sift_serve::wire::setup::{SetupStep, led};

use crate::setup::spoken::spoken;
use crate::watching::Look;

const MOST_TYPED: u64 = 4 << 10;
const PARTS: u32 = 5;
const ENDED: &str = "the input ended before every question was answered, and nothing was changed: run `sift setup` \
                     again, or give the answers as flags, which `sift setup --help` lists";
const HEADER: &str = "     _  __ _\n ___(_)/ _| |_\n(_-<| |  _|  _|\n/__/|_|_|  \\__|";
const WELCOME: &str = "Search your own files by words and by meaning.\n\
                       Two things to settle, then sift gets this machine ready.";

pub struct Console<'a> {
    pub input: &'a mut dyn BufRead,
    pub said: &'a mut (dyn Write + Send),
    pub told: &'a mut dyn Write,
    pub attended: bool,
    pub screen: Screen,
    pub invoked: &'a str,
    pub watched_every: Duration,
}

fn unquoted(answer: &str) -> &str {
    let within = |mark: &char| answer.strip_prefix(*mark)?.strip_suffix(*mark);
    ['"', '\''].iter().find_map(within).unwrap_or(answer)
}

pub(crate) fn unwritten(error: impl Display) -> Fault {
    Fault::Failed(format!("what setup has to say could not be written: {error}"))
}

fn unread(error: impl Display) -> Fault {
    Fault::Refused(format!("the answer could not be read, and nothing was changed: {error}"))
}

impl Console<'_> {
    pub(crate) fn look(&mut self) -> Look<'_> {
        let drawn = self.attended && self.screen.drawn();
        Look { said: &mut *self.said, every: drawn.then_some(self.watched_every) }
    }

    pub fn open(&mut self) -> Result<(), Fault> {
        if !self.attended {
            return Ok(());
        }
        let header = self.screen.painted(Paint::Lively, HEADER);
        self.say(&format!("\n{header}\n\n{WELCOME}"))
    }

    pub(crate) fn title(&mut self, step: u32, text: &str) -> Result<(), Fault> {
        let step = self.screen.painted(Paint::Faint, &format!("{step} of {PARTS}"));
        let (head, rest) = text.split_at(text.find('\n').unwrap_or(text.len()));
        self.say(&format!("\n{step}  {}{rest}", self.screen.painted(Paint::Strong, head)))
    }

    pub(crate) fn mark(&mut self, step: u32, text: &str) -> Result<(), Fault> {
        if self.attended { self.title(step, text) } else { Ok(()) }
    }

    pub(crate) fn say(&mut self, text: &str) -> Result<(), Fault> {
        writeln!(self.said, "{}", led(text, self.invoked)).map_err(unwritten)
    }

    pub(crate) fn note(&mut self, text: &str) -> Result<(), Fault> {
        if self.attended { self.say(&format!("  {text}")) } else { Ok(()) }
    }

    pub(crate) fn tell(&mut self, step: &SetupStep<'_>) -> Result<(), Fault> {
        if let Some(sentence) = spoken(step).filter(|_| self.attended) {
            self.say(&format!("  {sentence}"))?;
        }
        writeln!(self.told, "{}", step.line(self.invoked)).and_then(|()| self.told.flush()).map_err(unwritten)
    }

    pub(crate) fn ask(&mut self, question: &str, usual: &str) -> Result<String, Fault> {
        let proposed = if usual.is_empty() { String::new() } else { format!(" [{usual}]") };
        write!(self.said, "{question}{proposed}: ").and_then(|()| self.said.flush()).map_err(unwritten)?;
        let mut line = Vec::new();
        (&mut *self.input).take(MOST_TYPED).read_until(b'\n', &mut line).map_err(unread)?;
        if line.is_empty() {
            return Err(Fault::Refused(ENDED.to_owned()));
        }
        if wide(line.len()) == MOST_TYPED && !line.ends_with(b"\n") {
            return Err(unread(format!("it is longer than {MOST_TYPED} bytes")));
        }
        let answer = String::from_utf8(line).map_err(unread)?;
        let answer = unquoted(answer.trim());
        Ok(if answer.is_empty() { usual } else { answer }.to_owned())
    }
}
