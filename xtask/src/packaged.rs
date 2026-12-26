use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::files::walked;
use crate::package::{PROGRAMS_FOLDER, Parcel, Site, outside, packed};
use crate::processes::{Run, cleared, command, ran};
use crate::seal::hashed;
use crate::{records, tools};

pub const PACKAGED_VARIABLE: &str = "SIFT_PACKAGED";
pub const STALE: &str = "the package was not made from this tree, or was changed since: run `cargo xtask gate package \
                         packaged`";
const PLACE: &str = "sift-packaged";

pub enum Packing {
    Made(Parcel),
    Tried(Trial),
}

impl Packing {
    pub fn passed(&self, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
        match self {
            Self::Made(parcel) => {
                let library = std::env::var_os(tools::PDF.variable).map(PathBuf::from);
                let folders = outside(&|variable| std::env::var_os(variable), std::env::home_dir());
                packed(parcel, &Site { root, library: library.as_deref(), folders: &folders }, say)
            }
            Self::Tried(trial) => tried(trial, root, limit, say),
        }
    }
}

pub struct Trial {
    pub parcel: Parcel,
    pub tests: Run,
}

fn copy(root: &Path, folder: &str, place: &Path) -> io::Result<()> {
    for path in walked(root, folder)? {
        let target = place.join(path.strip_prefix(folder).unwrap_or(&path).trim_start_matches('/'));
        fs::create_dir_all(target.parent().unwrap_or(place))?;
        fs::copy(root.join(&path), target)?;
    }
    Ok(())
}

fn tested(trial: &Trial, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> io::Result<bool> {
    let place = std::env::temp_dir().join(format!("{PLACE}-{}", hashed(root.as_os_str().as_encoded_bytes())));
    let shown = place.display().to_string();
    if !cleared(&place, &shown, say) {
        return Ok(false);
    }
    let program = place.join(PROGRAMS_FOLDER).join(trial.parcel.programs.first().unwrap_or(&""));
    let mut tests = command(&trial.tests, root);
    tests.env(PACKAGED_VARIABLE, program);
    let passed = copy(root, trial.parcel.folder, &place).map(|()| ran(&mut tests, root, limit, say));
    let removed = cleared(&place, &shown, say);
    Ok(passed? && removed)
}

pub fn tried(trial: &Trial, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    let judged = match records::holds(root, trial.parcel.folder) {
        Ok(true) => tested(trial, root, limit, say),
        Ok(false) => {
            say(STALE);
            Ok(false)
        }
        Err(error) => Err(error),
    };
    judged.unwrap_or_else(|error| {
        say(&format!("the package cannot be tried: {error}"));
        false
    })
}
