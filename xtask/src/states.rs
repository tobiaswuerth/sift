use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::UNIX_EPOCH;

use crate::files::{REPLACING, walked};
use crate::holds::in_use;
use crate::places::placed;
use crate::seal::{HASH_LETTERS, hashed, hashed_whole};

const ENTRY_END: char = '\0';
const GROUND_MARK: char = '=';
pub const NO_FILE: &str = "gone";
pub const LARGEST_READ: u64 = 32 << 20;
pub const TOO_LARGE: &str = "unread:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileState {
    pub size: u64,
    pub changed: u128,
    pub hash: String,
}

pub type States = BTreeMap<String, FileState>;
pub type Look = BTreeMap<String, States>;

pub struct Ground {
    pub top: PathBuf,
    pub watched: Vec<String>,
}

pub struct Taken {
    pub look: Look,
    pub read: usize,
}

struct GroundSeen {
    states: States,
    read: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub ground: String,
    pub path: String,
    pub hash: String,
    pub came: bool,
}

impl Change {
    #[must_use]
    pub fn place(&self) -> String {
        format!("{}/{}", self.ground, self.path)
    }

    #[must_use]
    pub fn lost(&self) -> bool {
        self.hash == NO_FILE
    }
}

#[must_use]
pub fn key(folder: &Path) -> String {
    let real = fs::canonicalize(folder).unwrap_or_else(|_unfound| folder.to_path_buf());
    placed("", &real.to_string_lossy())
}

#[must_use]
pub fn place_of(file: &Path) -> String {
    let (folder, name) = (file.parent().unwrap_or(file), file.file_name().unwrap_or_default());
    format!("{}/{}", key(folder), name.to_string_lossy())
}

pub fn there<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map(Some),
    }
}

fn state(file: &Path, known: Option<&FileState>) -> io::Result<Option<FileState>> {
    let Some(met) = there(fs::symlink_metadata(file))? else { return Ok(None) };
    let (size, changed) = (met.len(), met.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
    if let Some(known) = known.filter(|known| known.size == size && known.changed == changed) {
        return Ok(Some(known.clone()));
    }
    let hash = if size > LARGEST_READ {
        let dated = hashed_whole(format!("{size} {changed}").as_bytes());
        Some(format!("{TOO_LARGE}{dated}").chars().take(HASH_LETTERS).collect())
    } else if met.is_symlink() {
        there(fs::read_link(file))?.map(|target| hashed_whole(target.to_string_lossy().as_bytes()))
    } else {
        there(fs::read(file))?.map(|bytes| hashed(&bytes))
    };
    Ok(hash.map(|hash| FileState { size, changed, hash }))
}

fn named(error: &io::Error, file: &Path) -> io::Error {
    let kind = if in_use(error) { io::ErrorKind::ResourceBusy } else { error.kind() };
    io::Error::new(kind, format!("{}: {error}", file.display()))
}

fn gathered(ground: &Ground, before: &States) -> io::Result<GroundSeen> {
    let mut states = States::new();
    for top in &ground.watched {
        let listed = there(walked(&ground.top, top)).map_err(|error| named(&error, &ground.top.join(top)))?;
        for path in listed.unwrap_or_default().into_iter().filter(|path| !path.ends_with(REPLACING)) {
            let file = ground.top.join(&path);
            let now = state(&file, before.get(&path)).map_err(|error| named(&error, &file))?;
            states.extend(now.map(|now| (path, now)));
        }
    }
    let read = states.iter().filter(|(path, now)| before.get(*path) != Some(now)).count();
    Ok(GroundSeen { states, read })
}

pub fn taken(grounds: &[Ground], known: &Look) -> io::Result<Taken> {
    let nothing = States::new();
    let places: Vec<String> = grounds.iter().map(|ground| key(&ground.top)).collect();
    let gathered: io::Result<Vec<GroundSeen>> = thread::scope(|scope| {
        let mut works = Vec::new();
        for (ground, place) in grounds.iter().zip(&places) {
            let before = known.get(place).unwrap_or(&nothing);
            works.push(scope.spawn(move || gathered(ground, before)));
        }
        works.into_iter().map(|work| work.join().unwrap_or_else(|panic| resume_unwind(panic))).collect()
    });
    let gathered = gathered?;
    let read = gathered.iter().map(|one| one.read).sum();
    Ok(Taken { look: places.into_iter().zip(gathered.into_iter().map(|one| one.states)).collect(), read })
}

#[must_use]
pub fn written(look: &Look) -> String {
    let mut text = String::new();
    for (ground, states) in look {
        text.push_str(&[GROUND_MARK, ENTRY_END].map(String::from).join(ground));
        for (path, FileState { size, changed, hash }) in states {
            text.extend([hash, " ", &size.to_string(), " ", &changed.to_string(), " ", path, "\0"]);
        }
    }
    text
}

struct Line<'text> {
    path: &'text str,
    state: FileState,
}

fn line(text: &str) -> Option<Line<'_>> {
    let mut parts = text.splitn(4, ' ');
    let hash = parts.next().filter(|hash| hash.len() == HASH_LETTERS)?.to_owned();
    let (size, changed) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(Line { path: parts.next()?, state: FileState { size, changed, hash } })
}

#[must_use]
pub fn parsed(text: &str) -> Option<Look> {
    let mut look = Look::new();
    let mut ground = None;
    for said in text.split_terminator(ENTRY_END) {
        if let Some(named) = said.strip_prefix(GROUND_MARK) {
            ground = Some(look.entry(named.to_owned()).or_default());
        } else {
            let Line { path, state } = line(said)?;
            ground.as_mut()?.insert(path.to_owned(), state);
        }
    }
    Some(look)
}

#[must_use]
pub fn changes(before: &Look, after: &Look) -> Vec<Change> {
    let mut found = Vec::new();
    for (ground, now) in after {
        let Some(then) = before.get(ground) else { continue };
        let change = |path: &String, hash: &str, came: bool| Change {
            ground: ground.clone(),
            path: path.clone(),
            hash: hash.to_owned(),
            came,
        };
        let differs = |path: &String, state: &FileState| then.get(path).is_none_or(|held| held.hash != state.hash);
        let differing = now.iter().filter(|(path, state)| differs(path, state));
        found.extend(differing.map(|(path, state)| change(path, &state.hash, !then.contains_key(path))));
        found.extend(then.keys().filter(|path| !now.contains_key(*path)).map(|path| change(path, NO_FILE, false)));
    }
    found
}
