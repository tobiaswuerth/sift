use std::path::{Path, PathBuf};

use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::rung::ENGINE_RECORD;

pub const PACKAGE_ENGINES: &str = "engines";
pub const ENGINE_PLAN: &str = "engine.plan";
const PREPARED_ENGINES: &str = "rtx";
const NAMELESS: &str = "gpu";

#[must_use]
pub fn gpu_folder(device: &str) -> String {
    let words = device.split(|letter: char| !letter.is_ascii_alphanumeric()).filter(|word| !word.is_empty());
    let named = words.map(str::to_ascii_lowercase).collect::<Vec<String>>().join("-");
    if named.is_empty() { NAMELESS.to_owned() } else { named }
}

#[must_use]
pub fn prepared_place(engines: &Path, place: usize) -> PathBuf {
    engines.join(place.to_string())
}

#[must_use]
pub fn prepared_engines(package: &Path, device: &str) -> PathBuf {
    package.join(PACKAGE_ENGINES).join(PREPARED_ENGINES).join(gpu_folder(device))
}

fn numbered(digits: &str) -> bool {
    !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit())
}

fn version_of(folder: &str, device: &str) -> Option<Vec<u64>> {
    let version = folder.strip_prefix(device).and_then(|rest| rest.strip_prefix('-'))?;
    version.split('.').map(|part| part.parse().ok().filter(|_| numbered(part))).collect()
}

pub(crate) fn sized(rung: &str) -> bool {
    rung.split_once('x').is_some_and(|(rows, tokens)| numbered(rows) && numbered(tokens))
}

pub(crate) fn recorded(files: &dyn Files, package: &Path, device: &str) -> Result<Vec<PathBuf>, Failure> {
    let (engines, device) = (package.join(PACKAGE_ENGINES), gpu_folder(device));
    let listed = files.list(&engines)?;
    let mut built: Vec<(Vec<u64>, &String)> =
        listed.iter().filter_map(|folder| Some((version_of(folder, &device)?, folder))).collect();
    built.sort_by(|one, other| other.0.cmp(&one.0));
    let mut sets = Vec::new();
    for (_, folder) in built {
        let version = engines.join(folder);
        for rung in files.list(&version)?.iter().filter(|rung| sized(rung)) {
            if files.list(&version.join(rung))?.iter().any(|name| name == ENGINE_RECORD) {
                sets.push(version.join(rung));
            }
        }
    }
    Ok(sets)
}

pub fn has_engine(files: &dyn Files, package: &Path, device: &str) -> Result<bool, Failure> {
    Ok(!recorded(files, package, device)?.is_empty())
}
