use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::{far, wide};
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_model::formula::Purpose;
use sift_model::offered::{FilePin, Provided};

const REPOSITORY: &str = "example-org/tiny";
const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";
const LICENCE: &str = "MIT";
const NOT_FOUND: u16 = 404;

pub struct Depot {
    folder: PathBuf,
    entry: Provided,
    asked: Mutex<Vec<String>>,
}

fn kept(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn gather(folder: &Path, under: &str, found: &mut Vec<String>) -> io::Result<()> {
    let mut entries = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = format!("{under}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            gather(&entry.path(), &format!("{name}/"), found)?;
        } else {
            found.push(name);
        }
    }
    Ok(())
}

impl Depot {
    pub fn stocked(package: &Path, name: &str, kind: Purpose) -> io::Result<Self> {
        let mut names = Vec::new();
        gather(package, "", &mut names)?;
        let mut pins = Vec::new();
        for file in names {
            let bytes = fs::read(package.join(&file))?;
            let hash = kept(ContentHash::of(&bytes).to_string());
            pins.push(FilePin { name: kept(file), length: wide(bytes.len()), hash });
        }
        let hash = package.file_name().map_or_default(|leaf| leaf.to_string_lossy().into_owned());
        let entry = Provided {
            name: kept(name.to_owned()),
            kind,
            hash: kept(hash),
            repository: REPOSITORY,
            revision: REVISION,
            licence: LICENCE,
            files: pins.leak(),
            engines: &[],
        };
        Ok(Self { folder: package.to_owned(), entry, asked: Mutex::default() })
    }

    #[must_use]
    pub const fn entry(&self) -> &Provided {
        &self.entry
    }

    pub fn asked(&self) -> Vec<String> {
        locked(&self.asked).clone()
    }

    pub fn bytes(&self, file: &str) -> io::Result<Vec<u8>> {
        fs::read(self.folder.join(file))
    }

    pub fn file(&self, address: &str) -> Option<String> {
        address.strip_prefix(&format!("{}/", self.entry.address())).map(str::to_owned)
    }
}

impl Transport for Depot {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        locked(&self.asked).push(format!("{}@{}", asked.address, asked.from));
        let held = self.file(asked.address).and_then(|file| fs::read(self.folder.join(file)).ok());
        let Some(bytes) = held else {
            return Ok(Arrival { answered: Served::Refused(NOT_FOUND), body: Box::new(io::empty()) });
        };
        let rest = bytes.get(far(asked.from)..).unwrap_or_default().to_vec();
        let answered = if asked.from == 0 { Served::Whole } else { Served::Part { from: asked.from } };
        Ok(Arrival { answered, body: Box::new(Cursor::new(rest)) })
    }
}
