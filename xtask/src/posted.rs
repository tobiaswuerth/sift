use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::files::{git_folder, replace, walked};
use crate::seal::hashed;

const GUARD_FOLDER: &str = "sift-guard";
const GUARD_PROGRAM: &str = if cfg!(windows) { "xtask.exe" } else { "xtask" };
const GUARD_WRITING: &str = "xtask.writing";
const PLACED_RECORD: &str = "placed";
const GUARD_SOURCES: &str = "xtask/src";

pub enum Placed {
    Here(PathBuf),
    Elsewhere(PathBuf),
}

struct Post {
    checkout: PathBuf,
    folder: PathBuf,
}

impl Post {
    fn of(root: &Path) -> io::Result<Self> {
        let git = git_folder(root)?;
        Ok(Self { checkout: git.parent().unwrap_or(&git).to_path_buf(), folder: git.join(GUARD_FOLDER) })
    }

    fn program(&self) -> PathBuf {
        self.folder.join(GUARD_PROGRAM)
    }

    fn record(&self) -> io::Result<String> {
        Ok(format!("{}\n{}\n", hashed(&fs::read(self.program())?), sources(&self.checkout)?))
    }
}

fn sources(root: &Path) -> io::Result<String> {
    let mut listed = String::new();
    if root.join(GUARD_SOURCES).is_dir() {
        for path in walked(root, GUARD_SOURCES)? {
            listed.push_str(&hashed(&fs::read(root.join(&path))?));
            listed.extend([" ", path.as_str(), "\n"]);
        }
    }
    Ok(hashed(listed.as_bytes()))
}

fn unlike(program: &Path, placed: &Path) -> io::Result<bool> {
    match fs::File::options().append(true).open(placed) {
        Ok(_unused) => Ok(fs::read(program)? != fs::read(placed)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn lay(post: &Post, program: &Path) -> io::Result<()> {
    let writing = post.folder.join(GUARD_WRITING);
    fs::copy(program, &writing)?;
    fs::File::options().append(true).open(&writing)?.sync_all()?;
    fs::rename(&writing, post.program())
}

pub fn place(root: &Path, program: &Path) -> io::Result<Placed> {
    let post = Post::of(root)?;
    if fs::canonicalize(root)? != fs::canonicalize(&post.checkout)? {
        return Ok(Placed::Elsewhere(post.checkout));
    }
    fs::create_dir_all(&post.folder)?;
    if unlike(program, &post.program())? {
        lay(&post, program)?;
    }
    replace(&post.folder.join(PLACED_RECORD), post.record()?.as_bytes())?;
    Ok(Placed::Here(post.program()))
}

fn judged(root: &Path) -> io::Result<Vec<String>> {
    let post = Post::of(root)?;
    if sources(&post.checkout)? != sources(root)? {
        return Ok(Vec::new());
    }
    let held = fs::read_to_string(post.folder.join(PLACED_RECORD));
    if held.is_ok_and(|held| post.record().is_ok_and(|now| now == held)) {
        return Ok(Vec::new());
    }
    let (program, checkout) = (post.program(), post.checkout.display());
    Ok(vec![format!(
        "the guard {} is missing, was changed, or was built from other sources than {checkout} holds, so sub-agents \
         are not held to the rules as they stand: run `cargo xtask seal` in {checkout}",
        program.display()
    )])
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    judged(root).unwrap_or_else(|error| vec![format!("the guard of the sub-agents cannot be judged: {error}")])
}
