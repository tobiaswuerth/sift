use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_sched::pool::detach;

use crate::fault::StartFault;
use crate::launch::{NAP, cut, spawn, spawn_beside};
use crate::searched::LibraryPath;

type Hearing = Arc<Mutex<Option<io::Result<Vec<u8>>>>>;

struct Exited {
    code: Option<i32>,
}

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

fn hearing(from: Option<impl Read + Send + 'static>, most: usize) -> Result<Hearing, StartFault> {
    let output = Hearing::default();
    let from = from.ok_or_else(|| StartFault::Failed(UNPIPED.to_owned()))?;
    let told = Arc::clone(&output);
    detach("sift-start-listener".to_owned(), Box::new(move || *locked(&told) = Some(heard(from, most))))?;
    Ok(output)
}

fn attended(
    hearing: &Hearing,
    ended: &mut dyn FnMut() -> io::Result<Option<Exited>>,
    consulting: &Consulting<'_>,
) -> Result<Consulted, StartFault> {
    let Consulting { clock, deadline, most } = *consulting;
    let mut said: Option<Vec<u8>> = None;
    loop {
        said = said.or(locked(hearing).take().transpose()?);
        if said.as_ref().is_some_and(|output| output.len() > most) {
            return Err(StartFault::Wordy { most });
        }
        if let Some(Exited { code }) = ended()?
            && let Some(output) = said.take()
        {
            return Ok(Consulted { code, output });
        }
        if deadline.passed(clock) {
            return Err(StartFault::Late);
        }
        clock.rest(NAP);
    }
}

pub fn consult(program: &Path, arguments: &[OsString], consulting: &Consulting<'_>) -> Result<Consulted, StartFault> {
    consult_beside(program, arguments, None, consulting)
}

pub fn consult_beside(
    program: &Path,
    arguments: &[OsString],
    sought: Option<LibraryPath<'_>>,
    consulting: &Consulting<'_>,
) -> Result<Consulted, StartFault> {
    let started =
        sought.map_or_else(|| spawn(program, arguments, None), |sought| spawn_beside(program, arguments, sought));
    let mut child = started?;
    child.stdin = None;
    let hearing = hearing(child.stdout.take(), consulting.most);
    let mut ended = || Ok(child.try_wait()?.map(|status| Exited { code: status.code() }));
    let consulted = hearing.and_then(|hearing| attended(&hearing, &mut ended, consulting));
    if consulted.is_err() {
        cut(&mut child, consulting.clock);
    }
    consulted
}
