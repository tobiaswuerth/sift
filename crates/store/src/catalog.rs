use std::collections::BTreeMap;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::{Container, packed};
use crate::failure::Failure;
use crate::files::Io;
use crate::manifest::{Manifest, catalog_name};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Held { size: u64, changed: u64, content: Option<ContentHash> },
    Failed { size: u64, changed: u64, reason: String },
    Gone,
}

impl State {
    #[must_use]
    pub const fn stamp(&self) -> Option<(u64, u64)> {
        match self {
            Self::Held { size, changed, .. } | Self::Failed { size, changed, .. } => Some((*size, *changed)),
            Self::Gone => None,
        }
    }

    #[must_use]
    pub const fn content(&self) -> Option<&ContentHash> {
        match self {
            Self::Held { content, .. } => content.as_ref(),
            Self::Failed { .. } | Self::Gone => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub state: State,
}

#[must_use]
pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.number(wide(entries.len()));
    for entry in entries {
        writer.text(&entry.path);
        match &entry.state {
            State::Gone => writer.byte(0),
            State::Held { size, changed, content } => {
                writer.byte(if content.is_some() { 1 } else { 2 });
                writer.number(*size);
                writer.number(*changed);
                writer.raw(content.as_ref().map_or(&[][..], |content| content.bytes().as_slice()));
            }
            State::Failed { size, changed, reason } => {
                writer.byte(3);
                writer.number(*size);
                writer.number(*changed);
                writer.text(reason);
            }
        }
    }
    packed(&[("rows", &writer.finish())])
}

pub fn decode(rows: &[u8]) -> Result<Vec<Entry>, Damaged> {
    let mut reader = Reader::new(rows);
    let mut entries = Vec::new();
    for _ in 0..reader.number()? {
        let path = reader.text()?.to_owned();
        entries.push(Entry { path, state: state(&mut reader)? });
    }
    if reader.is_empty() { Ok(entries) } else { Err(Damaged) }
}

fn state(reader: &mut Reader<'_>) -> Result<State, Damaged> {
    let kind = reader.byte()?;
    if kind == 0 {
        return Ok(State::Gone);
    }
    let (size, changed) = (reader.number()?, reader.number()?);
    match kind {
        1 => {
            let content = <[u8; 32]>::try_from(reader.raw(32)?).map_err(|_| Damaged)?;
            Ok(State::Held { size, changed, content: Some(ContentHash::from_bytes(content)) })
        }
        2 => Ok(State::Held { size, changed, content: None }),
        3 => Ok(State::Failed { size, changed, reason: reader.text()?.to_owned() }),
        _ => Err(Damaged),
    }
}

#[must_use]
pub fn merged(layers: impl IntoIterator<Item = Vec<Entry>>) -> Vec<Entry> {
    let mut newest: BTreeMap<String, State> = BTreeMap::new();
    for entry in layers.into_iter().flatten() {
        newest.insert(entry.path, entry.state);
    }
    let live = newest.into_iter().filter(|(_, state)| *state != State::Gone);
    live.map(|(path, state)| Entry { path, state }).collect()
}

pub fn read(io: Io<'_>, folder: &Path, manifest: &Manifest) -> Result<Vec<Entry>, Failure> {
    let mut layers = Vec::new();
    for id in &manifest.catalogs {
        let path = folder.join(catalog_name(*id));
        let rows = Container::open(io, &path)?.whole(io, "rows")?;
        layers.push(decode(&rows).map_err(|_| Failure::Damaged(path))?);
    }
    Ok(merged(layers))
}
