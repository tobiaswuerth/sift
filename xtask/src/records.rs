use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::{replace, walked};
use crate::seal::fingerprint;
use crate::tools;

const RECORD_ENDING: &str = ".record";
const COMPILER_LINE: usize = 1;

fn place(root: &Path, folder: &str) -> PathBuf {
    root.join(format!("{folder}{RECORD_ENDING}"))
}

fn stated(root: &Path, folder: &str, tree: &str, compiler: &str) -> io::Result<String> {
    let line = |path: String| Ok(format!("{} {path}\n", tools::fingerprint(&fs::read(root.join(&path))?)));
    let files = walked(root, folder)?.into_iter().map(line).collect::<io::Result<String>>()?;
    Ok(format!("{tree}\n{compiler}\n{files}"))
}

pub fn write(root: &Path, folder: &str, tree: &str, compiler: &str) -> io::Result<()> {
    replace(&place(root, folder), stated(root, folder, tree, compiler)?.as_bytes())
}

pub fn holds(root: &Path, folder: &str) -> io::Result<bool> {
    let held = match fs::read_to_string(place(root, folder)) {
        Ok(held) => held,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let compiler = held.lines().nth(COMPILER_LINE).unwrap_or_default();
    Ok(held == stated(root, folder, &fingerprint(root)?, compiler)?)
}
