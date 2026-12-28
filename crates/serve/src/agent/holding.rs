use std::path::Path;
use std::sync::Arc;

use sift_agent::door::{AgentDoor, clear, end};
use sift_core::time::Deadline;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::secret::fresh;
use sift_plan::hung::{WORKER_SILENT, silent};
use sift_reach::dial::Dialer;
use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::agent::door::{DOOR_LOOK, DOOR_READ, announced, tended};

pub const AGENT_TOKEN: &str = "agent.token";
const TOKEN_DRAFT: &str = "agent.token.new";
const MOST_TOKEN_FILE: u64 = 1 << 10;
const AGENT_STAYS: &str = "the agent did not end within ten seconds: it may still be closing its model workers; \
     look again, and end its process by hand if it stays";

pub enum FolderClaim<'a> {
    Quiet,
    Listening { replaced: &'a dyn Fn() },
}

impl<'a> FolderClaim<'a> {
    fn over(&self, door: Option<&AgentDoor>) -> Option<&'a dyn Fn()> {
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

pub fn ended(home: &Home, folder: &Path) -> Result<bool, Fault> {
    let Some(AgentDoor { address, token, .. }) = tended(home, folder)? else { return Ok(false) };
    let stream = Dialer::timed(Arc::clone(&home.clock)).connected(&address, DOOR_READ).map_err(Fault::failed)?;
    stream.set_read_timeout(Some(WORKER_SILENT)).map_err(Fault::failed)?;
    stream.set_write_timeout(Some(WORKER_SILENT)).map_err(Fault::failed)?;
    let (mut to, mut from) = (&stream, &stream);
    if let Some(refused) = end(&mut to, &mut from, &token).map_err(Fault::failed)? {
        return Err(Fault::failed(format!("the agent refused to end: {refused}")));
    }
    let began = home.clock.now();
    loop {
        let left = announced(home, folder);
        if matches!(&left, Ok(door) if door.as_ref().is_none_or(|door| door.address != address)) {
            return Ok(true);
        }
        if silent(began, home.clock.now()) {
            return Err(left.err().map_or_else(|| Fault::failed(AGENT_STAYS), Fault::from));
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
        if let Some(replaced) = replaced
            && ended(home, folder)?
        {
            replaced();
        } else if (door.is_some() && replaced.is_none()) || silent(began, home.clock.now()) {
            return Ok(None);
        }
        home.clock.rest(DOOR_LOOK);
    }
}
