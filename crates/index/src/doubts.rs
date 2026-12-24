use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::Manifest;
use sift_store::publish::{cleared, place};

const DOUBTS: &str = "DOUBTED";

pub(crate) fn recalled(io: Io<'_>, folder: &Path, manifest: &Manifest) -> Result<BTreeSet<PathBuf>, Failure> {
    let note = match io.whole(&folder.join(DOUBTS)) {
        Err(Failure::Missing(_) | Failure::Damaged(_)) => return Ok(BTreeSet::new()),
        read => read?,
    };
    let note = String::from_utf8_lossy(&note);
    let doubted = |name: &String| note.lines().any(|line| line == name);
    Ok(manifest.names().into_iter().filter(doubted).map(|name| folder.join(name)).collect())
}

pub(crate) fn note(files: &dyn Files, folder: &Path, doubted: &BTreeSet<PathBuf>) -> Result<(), Failure> {
    if doubted.is_empty() {
        return cleared(files, &folder.join(DOUBTS)).map(drop);
    }
    let within = |path: &PathBuf| path.strip_prefix(folder).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let names: Vec<String> = doubted.iter().map(within).collect();
    place(files, folder, DOUBTS, names.join("\n").as_bytes())
}
