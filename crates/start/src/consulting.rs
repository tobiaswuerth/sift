use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_sched::pool::detach;

use crate::fault::StartFault;
use crate::launch::{NAP, cut, spawn};

const UNPIPED: &str = "what it says cannot be read";

#[derive(Clone, Copy)]
pub struct Consulting<'a> {
    pub clock: &'a dyn Clock,
    pub deadline: Deadline,
    pub most: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consulted {
    pub code: Option<i32>,
    pub output: Vec<u8>,
}

fn heard(from: impl Read, most: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.take(wide(most).saturating_add(1)).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn consult(program: &Path, arguments: &[OsString], consulting: &Consulting<'_>) -> Result<Consulted, StartFault> {
    let Consulting { clock, deadline, most } = *consulting;
    let mut child = spawn(program, arguments, None)?;
    child.stdin = None;
    let output = Arc::new(Mutex::new(None));
    let from = child.stdout.take().ok_or_else(|| StartFault::Failed(UNPIPED.to_owned()))?;
    let hearing = Arc::clone(&output);
    detach("sift-start-listener".to_owned(), Box::new(move || *locked(&hearing) = Some(heard(from, most))))?;
    loop {
        if let Some(ended) = child.try_wait()?
            && let Some(output) = locked(&output).take()
        {
            let output = output?;
            let fits = output.len() <= most;
            return if fits { Ok(Consulted { code: ended.code(), output }) } else { Err(StartFault::Wordy { most }) };
        }
        if deadline.passed(clock) {
            cut(&mut child, clock)?;
            return Err(StartFault::Late);
        }
        clock.rest(NAP);
    }
}
