use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use sift_core::hash::{ContentHash, Hashing};
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::{Files, replace};

use crate::json;
use crate::libraries::{Libraries, ModelRoute};
use crate::reading::{hashed, within};
use crate::supplied::supplied;
use crate::unfit::piece;

pub const PREPARED_RECORD: &str = "prepared.json";
pub const MOST_PREPARED_RECORD: u64 = 64 << 10;
pub const READ_AT_EACH_LOAD: u64 = 1 << 20;
const WRITTEN_ONCE: [&str; 2] = [".onnx", ".engine"];
const MADE_FOR: &str = "made_for";
const DEVICE: &str = "device";
const LIBRARIES_RUN: &str = "libraries";
const PACKAGE: &str = "package";
const SHAPES_ASKED: &str = "shapes";
const FILES: &str = "files";
const BYTES: &str = "bytes";
const HASH: &str = "hash";
const UNFINISHED: &str = "preparing it had not been finished";
const OTHER_LIBRARIES: &str = "it had been prepared by other versions of the libraries that run it";
const OTHER_PACKAGE: &str = "it had been prepared from other files of the model";
const OTHER_SHAPES: &str = "it had been prepared for other shapes";
const LIBRARY_ABSENT: &str = "absent";

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileWritten {
    bytes: u64,
    hash: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedFor {
    pub device: String,
    pub libraries: ContentHash,
    pub package: ContentHash,
    pub shapes: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRecord {
    made_for: PreparedFor,
    files: BTreeMap<String, FileWritten>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RecordFlaw(String);

#[derive(Debug, PartialEq, Eq)]
pub enum PreparedFound {
    Nothing,
    Whole(PreparedRecord),
    Amiss(String),
}

fn hash_in(map: &Map<String, Value>, key: &str) -> Result<ContentHash, RecordFlaw> {
    let found = json::field(map, key, RecordFlaw)?.as_str().and_then(ContentHash::parsed);
    found.ok_or_else(|| RecordFlaw(format!("has a `{key}` that is no hash")))
}

fn file_written(value: &Value) -> Result<FileWritten, RecordFlaw> {
    let map = json::object(value, "a file", &[BYTES, HASH], RecordFlaw)?;
    let bytes = json::field(map, BYTES, RecordFlaw)?.as_u64();
    let bytes = bytes.ok_or_else(|| RecordFlaw(format!("has a `{BYTES}` that is not a whole number")))?;
    Ok(FileWritten { bytes, hash: hash_in(map, HASH)? })
}

fn written_once(files: &dyn Files, folder: &Path) -> Result<Vec<String>, Failure> {
    let mut found = Vec::new();
    for part in files.list(folder)?.into_iter().filter(|name| !name.contains('.')) {
        let names = files.list(&folder.join(&part))?;
        let kept = names.into_iter().filter(|name| WRITTEN_ONCE.iter().any(|ending| name.ends_with(ending)));
        found.extend(kept.map(|name| format!("{part}/{name}")));
    }
    found.sort_unstable();
    Ok(found)
}

fn compilers(runtime: &Path, providers: &Path) -> Vec<PathBuf> {
    let needed = supplied(ModelRoute::Rtx).map_or_default(Libraries::kinds);
    let mut names: Vec<&str> = needed.into_iter().flatten().map(|needed| needed.library.name).collect();
    names.sort_unstable();
    names.dedup();
    std::iter::once(runtime.to_owned()).chain(names.into_iter().map(|name| providers.join(name))).collect()
}

pub fn libraries_hash(
    files: &dyn Files,
    runtime: &Path,
    providers: &Path,
    deadline: Deadline,
) -> Result<ContentHash, Failure> {
    let mut hashing = Hashing::default();
    for library in compilers(runtime, providers) {
        let found = match hashed(files, &library, deadline) {
            Err(Failure::Missing(_)) => LIBRARY_ABSENT.to_owned(),
            found => found?.to_string(),
        };
        hashing.add(found.as_bytes());
    }
    Ok(hashing.done())
}

impl PreparedFor {
    fn read(value: &Value) -> Result<Self, RecordFlaw> {
        let keys = [DEVICE, LIBRARIES_RUN, PACKAGE, SHAPES_ASKED];
        let map = json::object(value, "what it was made for", &keys, RecordFlaw)?;
        let device = json::field(map, DEVICE, RecordFlaw)?.as_str();
        let device = device.ok_or_else(|| RecordFlaw(format!("has a `{DEVICE}` that is no text")))?;
        Ok(Self {
            device: device.to_owned(),
            libraries: hash_in(map, LIBRARIES_RUN)?,
            package: hash_in(map, PACKAGE)?,
            shapes: hash_in(map, SHAPES_ASKED)?,
        })
    }

    fn written(&self) -> Value {
        let hash = |hash: ContentHash| hash.to_string();
        json!({
            DEVICE: self.device,
            LIBRARIES_RUN: hash(self.libraries),
            PACKAGE: hash(self.package),
            SHAPES_ASKED: hash(self.shapes),
        })
    }

    fn unlike(&self, now: &Self) -> Option<String> {
        if self.device != now.device {
            let (before, now) = (piece(&self.device), piece(&now.device));
            return Some(format!("it had been prepared for {before}, and this is {now}"));
        }
        if self.libraries != now.libraries {
            return Some(OTHER_LIBRARIES.to_owned());
        }
        if self.package != now.package {
            return Some(OTHER_PACKAGE.to_owned());
        }
        (self.shapes != now.shapes).then(|| OTHER_SHAPES.to_owned())
    }
}

impl PreparedRecord {
    pub fn of(files: &dyn Files, folder: &Path, made_for: PreparedFor, deadline: Deadline) -> Result<Self, Failure> {
        let mut written = BTreeMap::new();
        for name in written_once(files, folder)? {
            let path = folder.join(&name);
            written.insert(name, FileWritten { bytes: files.length(&path)?, hash: hashed(files, &path, deadline)? });
        }
        Ok(Self { made_for, files: written })
    }

    pub fn read(bytes: &[u8]) -> Result<Self, RecordFlaw> {
        let parsed = json::parsed(bytes, RecordFlaw)?;
        let map = json::object(&parsed, "what was prepared", &[MADE_FOR, FILES], RecordFlaw)?;
        let listed = json::field(map, FILES, RecordFlaw)?.as_object();
        let listed = listed.ok_or_else(|| RecordFlaw(format!("has `{FILES}` that are no JSON object")))?;
        let files = listed.iter().map(|(name, value)| Ok((name.clone(), file_written(value)?)));
        Ok(Self {
            made_for: PreparedFor::read(json::field(map, MADE_FOR, RecordFlaw)?)?,
            files: files.collect::<Result<_, RecordFlaw>>()?,
        })
    }

    #[must_use]
    pub fn written(&self) -> String {
        let file = |(name, FileWritten { bytes, hash }): (&String, &FileWritten)| {
            (name.clone(), json!({ BYTES: bytes, HASH: hash.to_string() }))
        };
        let files: Map<String, Value> = self.files.iter().map(file).collect();
        json!({ MADE_FOR: self.made_for.written(), FILES: files }).to_string()
    }

    pub fn keep(&self, files: &dyn Files, folder: &Path) -> Result<(), Failure> {
        replace(files, &folder.join(PREPARED_RECORD), self.written().as_bytes())
    }

    pub fn altered(&self, files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Option<String>, Failure> {
        self.unlike(files, folder, FilesRead { most: u64::MAX, deadline })
    }

    fn unlike(&self, files: &dyn Files, folder: &Path, read: FilesRead) -> Result<Option<String>, Failure> {
        let lying = written_once(files, folder)?;
        if let Some(missing) = self.files.keys().find(|name| !lying.contains(name)) {
            return Ok(Some(format!("its file {} was gone", piece(missing))));
        }
        for name in lying {
            let Some(FileWritten { bytes, hash }) = self.files.get(&name) else {
                return Ok(Some(format!("a file {} lay there that sift had not written", piece(&name))));
            };
            let path = folder.join(&name);
            let length = files.length(&path)?;
            if length != *bytes || (length <= read.most && hashed(files, &path, read.deadline)? != *hash) {
                return Ok(Some(format!("its file {} was no longer as sift had written it", piece(&name))));
            }
        }
        Ok(None)
    }
}

#[derive(Clone, Copy)]
struct FilesRead {
    most: u64,
    deadline: Deadline,
}

pub fn prepared_found(
    files: &dyn Files,
    folder: &Path,
    made_for: &PreparedFor,
    deadline: Deadline,
) -> Result<PreparedFound, Failure> {
    if files.list(folder)?.is_empty() {
        return Ok(PreparedFound::Nothing);
    }
    let noted = match within(files, &folder.join(PREPARED_RECORD), MOST_PREPARED_RECORD, deadline) {
        Err(Failure::Missing(_)) => return Ok(PreparedFound::Amiss(UNFINISHED.to_owned())),
        noted => noted?,
    };
    let long = || RecordFlaw(format!("is larger than {MOST_PREPARED_RECORD} bytes"));
    let record = match noted.ok_or_else(long).and_then(|bytes| PreparedRecord::read(&bytes)) {
        Err(RecordFlaw(what)) => return Ok(PreparedFound::Amiss(format!("its record {what}"))),
        Ok(record) => record,
    };
    if let Some(why) = record.made_for.unlike(made_for) {
        return Ok(PreparedFound::Amiss(why));
    }
    let unlike = record.unlike(files, folder, FilesRead { most: READ_AT_EACH_LOAD, deadline })?;
    Ok(unlike.map_or(PreparedFound::Whole(record), PreparedFound::Amiss))
}
