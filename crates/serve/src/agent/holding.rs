use std::path::Path;
use std::sync::Arc;

use sift_agent::door::{AgentDoor, EndTold, clear, end};
use sift_core::time::Deadline;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::secret::fresh;
use sift_plan::hung::{WORKER_SILENT, silent};
use sift_reach::dial::Dialer;
use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::agent::door::{DOOR_LOOK, DOOR_READ, announced, tended};
use crate::agent::parting::Parting;

pub const AGENT_TOKEN: &str = "agent.token";
const TOKEN_DRAFT: &str = "agent.token.new";
const MOST_TOKEN_FILE: u64 = 1 << 10;
const AGENT_STAYS: &str = "the agent did not end within ten seconds: it may still be closing its model workers; \
     look again, and end its process by hand if it stays";

pub enum FolderClaim<'a> {
    Quiet,
    Listening { replaced: &'a dyn Fn(&Parting) },
}

impl<'a> FolderClaim<'a> {
    fn over(&self, door: Option<&AgentDoor>) -> Option<&'a dyn Fn(&Parting)> {
        match self {
            Self::Listening { replaced } if door.is_some_and(|door| door.listens.is_none()) => Some(*replaced),
            Self::Listening { .. } | Self::Quiet => None,
        }
    }
}

pub fn kept_token(home: &Home, folder: &Path) -> Result<String, Fault> {
    let (files, path) = (home.files.as_ref(), folder.join(AGENT_TOKEN));
    let deadline = Deadline::within(home.clock.as_ref(), DOOR_READ);
    let kept = match files.length(&path) {
        Ok(length) => files.read(&path, 0, length.min(MOST_TOKEN_FILE), deadline)?,
        Err(Failure::Missing(_)) => Vec::new(),
        Err(failure) => return Err(failure.into()),
    };
    let kept = String::from_utf8_lossy(&kept).trim().to_owned();
    if !kept.is_empty() {
        return Ok(kept);
    }
    let token = fresh()?;
    let draft = folder.join(TOKEN_DRAFT);
    clear(files, &draft)?;
    files.write(&draft, token.as_bytes())?;
    files.rename(&draft, &path)?;
    files.settle(folder)?;
    Ok(token)
}

fn asked_to_end(home: &Home, door: &AgentDoor) -> Result<EndTold, Fault> {
    let stream = Dialer::timed(Arc::clone(&home.clock)).connected(&door.address, DOOR_READ).map_err(Fault::failed)?;
    stream.set_read_timeout(Some(WORKER_SILENT)).map_err(Fault::failed)?;
    stream.set_write_timeout(Some(WORKER_SILENT)).map_err(Fault::failed)?;
    let (mut to, mut from) = (&stream, &stream);
    end(&mut to, &mut from, &door.token).map_err(Fault::failed)
}

pub fn ended(home: &Home, folder: &Path) -> Result<Parting, Fault> {
    let Some(asked) = tended(home, folder)? else { return Ok(Parting::Unneeded) };
    let (parting, unasked) = match asked_to_end(home, &asked) {
        Ok(EndTold::Refused(why)) => return Err(Fault::failed(format!("the agent refused to end: {why}"))),
        Ok(EndTold::Ended(held)) => (held.map_or(Parting::Untold, Parting::Held), None),
        Err(fault) => (Parting::Untold, Some(fault)),
    };
    let began = home.clock.now();
    loop {
        let left = tended(home, folder);
        if matches!(&left, Ok(door) if door.as_ref().is_none_or(|door| door.address != asked.address)) {
            return Ok(parting);
        }
        if silent(began, home.clock.now()) {
            let stays = || left.err().map_or_else(|| Fault::failed(AGENT_STAYS), Fault::from);
            return Err(unasked.unwrap_or_else(stays));
        }
        home.clock.rest(DOOR_LOOK);
    }
}

pub fn agent_listens(home: &Home, folder: &Path) -> Result<bool, Fault> {
    Ok(tended(home, folder)?.is_some_and(|door| door.listens.is_some()))
}

pub fn claimed(home: &Home, folder: &Path, claim: &FolderClaim<'_>) -> Result<Option<Lock>, Fault> {
    let began = home.clock.now();
    loop {
        match Lock::hold(folder) {
            Err(Failure::Owned(_)) => {}
            held => return held.map(Some).map_err(Fault::from),
        }
        let door = announced(home, folder)?;
        let replaced = claim.over(door.as_ref());
        let parting = if replaced.is_some() { ended(home, folder)? } else { Parting::Unneeded };
        if let Some(replaced) = replaced.filter(|_| parting != Parting::Unneeded) {
            replaced(&parting);
        } else if (door.is_some() && replaced.is_none()) || silent(began, home.clock.now()) {
            return Ok(None);
        }
        home.clock.rest(DOOR_LOOK);
    }
}
