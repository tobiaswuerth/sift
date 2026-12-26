use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::places::{beneath, placed};
use crate::seal::SEALED;

pub const GIT_FOLDER: &str = ".git";
const GIT_POINTER: &str = "gitdir";
const GIT_HEAD: &str = "HEAD";
const SCRATCH: &str = "scratchpad";
const SCRATCH_DEPTH: usize = 3;
const SESSIONS: &str = "claude";
const GUARDED: &[&str] = &["proof", GIT_FOLDER];
const WORKTREES: &str = ".claude/worktrees/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grounds {
    pub trees: Vec<PathBuf>,
    pub temp: PathBuf,
}

pub enum Ruling {
    Free,
    Held(&'static str),
    Outside,
}

fn spelled(path: &Path) -> String {
    placed("", &path.to_string_lossy())
}

#[must_use]
pub fn worktree(inner: &[&str]) -> bool {
    matches!(inner, [_, _, _, ..])
        && WORKTREES.split_terminator('/').zip(inner).all(|(own, part)| part.eq_ignore_ascii_case(own))
}

fn gate(tree: &str, place: &str) -> Option<&'static str> {
    let inner = beneath(place, tree)?;
    let first = match inner.as_slice() {
        [_, _, _, rest @ ..] if worktree(&inner) => rest.first(),
        inner => inner.first(),
    }?;
    SEALED.iter().chain(GUARDED).copied().find(|top| first.eq_ignore_ascii_case(top))
}

fn real(named: &Path) -> Option<PathBuf> {
    for at in named.ancestors() {
        if let Ok(real) = fs::canonicalize(at) {
            return named.strip_prefix(at).map(|rest| real.join(rest)).ok();
        }
        if fs::symlink_metadata(at).is_ok_and(|entry| entry.file_type().is_symlink()) {
            return None;
        }
    }
    Some(named.to_path_buf())
}

pub fn pointed(file: &Path) -> io::Result<PathBuf> {
    let written = fs::read_to_string(file)?;
    let named = written.trim();
    Ok(PathBuf::from(named.strip_prefix("gitdir:").unwrap_or(named).trim()))
}

pub fn common(root: &Path) -> io::Result<PathBuf> {
    let git = root.join(GIT_FOLDER);
    if git.is_dir() {
        return Ok(git);
    }
    let own = pointed(&git)?;
    own.ancestors().nth(2).map(Path::to_path_buf).ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn trees(root: &Path) -> io::Result<Vec<PathBuf>> {
    let common = common(root)?;
    let mut found: Vec<PathBuf> = common.parent().map(Path::to_path_buf).into_iter().collect();
    let listed = common.join("worktrees");
    if !listed.is_dir() {
        return Ok(found);
    }
    for entry in fs::read_dir(listed)? {
        if let Ok(pointer) = pointed(&entry?.path().join(GIT_POINTER)) {
            found.extend(pointer.parent().map(Path::to_path_buf));
        }
    }
    Ok(found)
}

#[must_use]
pub fn homestead(root: &Path, program: &Path) -> PathBuf {
    let kept = program.ancestors().nth(2).filter(|folder| folder.join(GIT_HEAD).is_file());
    kept.and_then(Path::parent).unwrap_or(root).to_path_buf()
}

impl Grounds {
    #[must_use]
    pub fn read(root: &Path, temp: PathBuf) -> Self {
        Self { trees: trees(root).unwrap_or_else(|_unread| vec![root.to_path_buf()]), temp }
    }

    fn scratch(&self, place: &str) -> bool {
        let parts = beneath(place, &spelled(&self.temp)).unwrap_or_default();
        parts.first().is_some_and(|first| first.to_lowercase().starts_with(SESSIONS))
            && parts.get(SCRATCH_DEPTH).is_some_and(|part| part.eq_ignore_ascii_case(SCRATCH))
    }

    fn gate(&self, place: &str) -> Option<&'static str> {
        self.trees.iter().find_map(|tree| gate(&spelled(tree), place))
    }

    fn hold(&self, place: &str) -> bool {
        self.trees.iter().any(|tree| beneath(place, &spelled(tree)).is_some()) || self.scratch(place)
    }

    fn followed(&self, place: &str) -> Option<String> {
        let tops = self.trees.iter().chain([&self.temp]);
        let named = tops.into_iter().find_map(|top| {
            beneath(place, &spelled(top)).map(|parts| parts.iter().fold(top.clone(), |path, part| path.join(part)))
        });
        real(&named?).map(|path| spelled(&path))
    }

    fn resolved(&self) -> Self {
        let followed = |path: &PathBuf| real(path).unwrap_or_else(|| path.clone());
        Self { trees: self.trees.iter().map(followed).collect(), temp: followed(&self.temp) }
    }

    #[must_use]
    pub fn ruled(&self, place: &str) -> Ruling {
        if let Some(top) = self.gate(place) {
            return Ruling::Held(top);
        }
        let Some(followed) = Some(place).filter(|place| self.hold(place)).and_then(|place| self.followed(place)) else {
            return Ruling::Outside;
        };
        let resolved = self.resolved();
        match resolved.gate(&followed) {
            Some(top) => Ruling::Held(top),
            None if resolved.hold(&followed) => Ruling::Free,
            None => Ruling::Outside,
        }
    }

    #[must_use]
    pub fn told(&self, word: &str) -> String {
        let repository = self.trees.first().map_or_else(String::new, |tree| tree.display().to_string());
        let scratch = self.temp.join(SESSIONS).display().to_string();
        format!(
            "{word}: a sub-agent writes and deletes in two places only, the repository with its worktrees \
             ({repository}) and the scratch folder of its session (under {scratch}): use a full path in one of them"
        )
    }
}
