use std::path::{Path, PathBuf};

use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::rung::ENGINE_RECORD;

pub const PACKAGE_ENGINES: &str = "engines";
pub const ENGINE_PLAN: &str = "engine.plan";
const NAMELESS: &str = "gpu";

#[must_use]
pub fn gpu_folder(device: &str) -> String {
    let words = device.split(|letter: char| !letter.is_ascii_alphanumeric()).filter(|word| !word.is_empty());
    let named = words.map(str::to_ascii_lowercase).collect::<Vec<String>>().join("-");
    if named.is_empty() { NAMELESS.to_owned() } else { named }
}

fn numbered(digits: &str) -> bool {
    !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
}

fn built_for(folder: &str, device: &str) -> bool {
    let version = folder.strip_prefix(device).and_then(|rest| rest.strip_prefix('-'));
    version.is_some_and(|version| version.split('.').all(numbered))
}

pub(crate) fn sized(rung: &str) -> bool {
    rung.split_once('x').is_some_and(|(rows, tokens)| numbered(rows) && numbered(tokens))
}

pub(crate) fn recorded(files: &dyn Files, package: &Path, device: &str) -> Result<Vec<PathBuf>, Failure> {
    let (engines, device) = (package.join(PACKAGE_ENGINES), gpu_folder(device));
    let mut sets = Vec::new();
    for folder in files.list(&engines)?.iter().filter(|folder| built_for(folder, &device)) {
        let built = engines.join(folder);
        for rung in files.list(&built)?.iter().filter(|rung| sized(rung)) {
            if files.list(&built.join(rung))?.iter().any(|name| name == ENGINE_RECORD) {
                sets.push(built.join(rung));
            }
        }
    }
    Ok(sets)
}

pub fn has_engine(files: &dyn Files, package: &Path, device: &str) -> Result<bool, Failure> {
    Ok(!recorded(files, package, device)?.is_empty())
}
