use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::children;
use crate::waits::{ANSWER, answered};

const SKIPPED: &[&str] = &[".git", "target"];
const PRIVATE_LIST: &str = "info/private";

pub fn git(root: &Path, arguments: &[&str]) -> io::Result<String> {
    let output = answered(children::program("git").args(arguments).current_dir(root), ANSWER)?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(io::Error::other(format!("git {} failed: {}", arguments.join(" "), said.trim())));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn listed(root: &Path, arguments: &[&str]) -> io::Result<Vec<String>> {
    let all = git(root, arguments)?;
    Ok(all.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect())
}

pub fn present(root: &Path) -> io::Result<Vec<String>> {
    listed(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
}

pub fn git_folder(root: &Path) -> io::Result<PathBuf> {
    let common = git(root, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    Ok(PathBuf::from(common.trim()))
}

pub fn private_list(root: &Path) -> io::Result<PathBuf> {
    Ok(git_folder(root)?.join(PRIVATE_LIST))
}

#[must_use]
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

pub fn walked(root: &Path, top: &str) -> io::Result<Vec<String>> {
    let mut found = Vec::new();
    gather(root, &root.join(top), &mut found)?;
    found.sort();
    Ok(found)
}

fn gather(root: &Path, at: &Path, found: &mut Vec<String>) -> io::Result<()> {
    if at.is_file() {
        found.push(relative(root, at));
        return Ok(());
    }
    for entry in fs::read_dir(at)? {
        let path = entry?.path();
        let skipped = path.parent() == Some(root) && SKIPPED.iter().any(|name| path.ends_with(name));
        if !skipped {
            gather(root, &path, found)?;
        }
    }
    Ok(())
}

const REPLACING: &str = ".writing";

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
