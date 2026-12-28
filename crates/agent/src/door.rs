use std::io::{self, Read, Write};
use std::path::Path;

use sift_core::time::Deadline;
use sift_proto::agent::{AgentHeld, AgentTold, CloseAnswer};
use sift_proto::asks::EngineAsk;
use sift_proto::stream::{receive_within, send};
use sift_store::failure::Failure;
use sift_store::files::Files;

pub const AGENT_DOOR: &str = "agent.door";
const DOOR_DRAFT: &str = "agent.door.new";
const MOST_DOOR: u64 = 4 << 10;
const MOST_END_REPLY: u64 = 2 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentDoor {
    pub address: String,
    pub token: String,
    pub listens: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EndTold {
    Refused(String),
    Ended(Option<AgentHeld>),
}

pub fn announce(files: &dyn Files, folder: &Path, door: &AgentDoor) -> Result<(), Failure> {
    let written = format!("{}\n{}\n{}\n", door.address, door.token, door.listens.as_deref().unwrap_or_default());
    let (draft, path) = (folder.join(DOOR_DRAFT), folder.join(AGENT_DOOR));
    clear(files, &draft)?;
    files.write(&draft, written.as_bytes())?;
    files.rename(&draft, &path)?;
    files.settle(folder)
}

pub fn found(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Option<AgentDoor>, Failure> {
    let path = folder.join(AGENT_DOOR);
    let length = match files.length(&path) {
        Ok(length) if length <= MOST_DOOR => length,
        Ok(_) | Err(Failure::Missing(_)) => return Ok(None),
        Err(failure) => return Err(failure),
    };
    let bytes = match files.read(&path, 0, length, deadline) {
        Ok(bytes) => bytes,
        Err(Failure::Missing(_)) => return Ok(None),
        Err(failure) => return Err(failure),
    };
    let written = String::from_utf8_lossy(&bytes);
    let mut lines = written.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some((address, token)) = lines.next().zip(lines.next()) else { return Ok(None) };
    let listens = lines.next().map(str::to_owned);
    Ok(Some(AgentDoor { address: address.to_owned(), token: token.to_owned(), listens }))
}

pub fn clear(files: &dyn Files, path: &Path) -> Result<(), Failure> {
    match files.remove(path) {
        Ok(()) | Err(Failure::Missing(_)) => Ok(()),
        Err(failure) => Err(failure),
    }
}

pub fn withdraw(files: &dyn Files, folder: &Path) -> Result<(), Failure> {
    clear(files, &folder.join(AGENT_DOOR))
}

pub fn end(to: &mut dyn Write, from: &mut dyn Read, token: &str) -> io::Result<EndTold> {
    send(to, &EngineAsk::Close { token: token.to_owned() })?;
    Ok(match receive_within::<CloseAnswer>(from, MOST_END_REPLY) {
        Ok(Some(CloseAnswer::Held(held))) => EndTold::Ended(Some(held)),
        Ok(Some(CloseAnswer::Told(AgentTold::Refused { reason, .. }))) => EndTold::Refused(reason),
        Ok(Some(CloseAnswer::Told(_)) | None) | Err(_) => EndTold::Ended(None),
    })
}
