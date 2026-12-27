use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::children;
use crate::waits::{ANSWER, answered, fed};

pub const OWN_IGNORES: &str = "--exclude-per-directory=.gitignore";
pub const RUST_FILE: &str = ".rs";
const SKIPPED: &[&str] = &[".git", ".claude/worktrees", "target"];
pub const UNFINDABLE: &str = "has a name that is no valid text, so no check could find the file again: rename it";
const PRIVATE_LIST: &str = "info/private";

pub fn git_bytes(root: &Path, arguments: &[&str]) -> io::Result<Vec<u8>> {
    output_of(arguments, answered(children::program("git").args(arguments).current_dir(root), ANSWER)?)
}

pub fn git_fed(root: &Path, arguments: &[&str], lines: &str) -> io::Result<Vec<u8>> {
    let mut command = children::program("git");
    output_of(arguments, fed(command.args(arguments).current_dir(root), lines.as_bytes().to_vec(), ANSWER)?)
}

fn output_of(arguments: &[&str], output: Output) -> io::Result<Vec<u8>> {
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(format!("git {} failed: {}", arguments.join(" "), said.trim())));
    }
    Ok(output.stdout)
}

pub fn git(root: &Path, arguments: &[&str]) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&git_bytes(root, arguments)?).into_owned())
}

fn listed(root: &Path, arguments: &[&str]) -> io::Result<Vec<String>> {
    names(&git(root, arguments)?)
}

pub fn names(all: &str) -> io::Result<Vec<String>> {
    if let Some(path) = all.split('\0').find(|path| path.contains(char::REPLACEMENT_CHARACTER)) {
        return Err(io::Error::other(format!("{path} {UNFINDABLE}")));
    }
    Ok(all.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

pub fn present(root: &Path) -> io::Result<Vec<String>> {
    listed(root, &["ls-files", "-z", "--cached", "--others", OWN_IGNORES])
}

pub fn git_folder(root: &Path) -> io::Result<PathBuf> {
    let common = git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    Ok(PathBuf::from(common.trim()))
}

pub fn own_folder(root: &Path) -> io::Result<PathBuf> {
    Ok(PathBuf::from(git(root, &["rev-parse", "--absolute-git-dir"])?.trim()))
}

pub fn private_list(root: &Path) -> io::Result<PathBuf> {
    Ok(git_folder(root)?.join(PRIVATE_LIST))
}

#[must_use]
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

pub fn walked(root: &Path, top: &str) -> io::Result<Vec<String>> {
    let start = root.join(top);
    if start.is_file() {
        return Ok(vec![relative(root, &start)]);
    }
    let mut found = Vec::new();
    gather(root, fs::read_dir(&start)?.collect::<io::Result<_>>()?, &mut found)?;
    found.sort();
    Ok(found)
}

pub fn entries(folder: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        listed => listed?.collect(),
    }
}

fn gather(root: &Path, listed: Vec<fs::DirEntry>, found: &mut Vec<String>) -> io::Result<()> {
    for entry in listed {
        let path = entry.path();
        let named = relative(root, &path);
        if !entry.file_type()?.is_dir() {
            found.push(named);
        } else if !SKIPPED.contains(&named.as_str()) {
            gather(root, entries(&path)?, found)?;
        }
    }
    Ok(())
}

pub const REPLACING: &str = ".writing";

pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(path))?;
    let mut named = path.as_os_str().to_owned();
    named.push(REPLACING);
    let writing = PathBuf::from(named);
    let mut file = fs::File::create(&writing)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    match fs::rename(&writing, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            fs::remove_file(&writing)?;
            Err(error)
        }
    }
}
