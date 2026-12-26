use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::sources::lexical;

pub const GIT_FOLDER: &str = ".git";
const GIT_POINTER: &str = "gitdir";
const SCRATCH: &str = "scratchpad";
const SCRATCH_DEPTH: usize = 3;
const SESSIONS: &str = "claude";
const LOCAL_SHARES: &[&str] = &["//?/", "//./", "//localhost/", "//127.0.0.1/"];
const DRIVE_MOUNTS: &[&str] = &["/cygdrive/", "/mnt/", "/"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grounds {
    pub trees: Vec<PathBuf>,
    pub temp: PathBuf,
}

fn component(part: &str) -> &str {
    if matches!(part, "." | "..") || (part.len() == 2 && part.ends_with(':')) {
        return part;
    }
    part.split(':').next().unwrap_or(part).trim_end_matches(['.', ' '])
}

#[must_use]
pub fn plain(path: &Path) -> String {
    let written = lexical(path).to_string_lossy().replace('\\', "/").to_lowercase();
    written.split('/').map(component).collect::<Vec<&str>>().join("/")
}

fn drive(rest: &str) -> Option<String> {
    let mut letters = rest.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    let behind = letters.as_str().trim_start_matches(['$', ':']);
    (behind.is_empty() || behind.starts_with('/')).then(|| format!("{letter}:/{}", behind.trim_start_matches('/')))
}

fn spelled(word: &str) -> String {
    let written = word.replace('\\', "/").to_lowercase();
    if let Some(rest) = LOCAL_SHARES.iter().find_map(|share| written.strip_prefix(share)) {
        return drive(rest).unwrap_or_else(|| written.clone());
    }
    DRIVE_MOUNTS.iter().find_map(|mount| written.strip_prefix(mount).and_then(drive)).unwrap_or(written)
}

#[must_use]
pub fn absolute(spelled: &str) -> bool {
    spelled.starts_with(['/', '~']) || spelled.chars().nth(1) == Some(':')
}

#[must_use]
pub fn placed(stand: &str, word: &str) -> String {
    let named = spelled(word);
    let full = if absolute(&named) { named } else { format!("{}/{named}", spelled(stand)) };
    plain(Path::new(&full))
}

fn within(place: &str, top: &Path) -> bool {
    let top = placed("", &top.to_string_lossy());
    place.strip_prefix(&top).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub fn pointed(file: &Path) -> io::Result<PathBuf> {
    let written = fs::read_to_string(file)?;
    let named = written.trim();
    Ok(PathBuf::from(named.strip_prefix("gitdir:").unwrap_or(named).trim()))
}

fn common(root: &Path) -> io::Result<PathBuf> {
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
        let pointer = pointed(&entry?.path().join(GIT_POINTER))?;
        found.extend(pointer.parent().map(Path::to_path_buf));
    }
    Ok(found)
}

impl Grounds {
    #[must_use]
    pub fn read(root: &Path, temp: PathBuf) -> Self {
        Self { trees: trees(root).unwrap_or_else(|_unread| vec![root.to_path_buf()]), temp }
    }

    fn scratch(&self, place: &str) -> bool {
        let temp = placed("", &self.temp.to_string_lossy());
        let Some(rest) = place.strip_prefix(&temp).and_then(|rest| rest.strip_prefix('/')) else { return false };
        let parts: Vec<&str> = rest.split('/').collect();
        parts.first().is_some_and(|first| first.starts_with(SESSIONS)) && parts.get(SCRATCH_DEPTH) == Some(&SCRATCH)
    }

    #[must_use]
    pub fn hold(&self, stand: Option<&str>, word: &str) -> bool {
        if stand.is_none() && !absolute(&spelled(word)) {
            return true;
        }
        let place = placed(stand.unwrap_or_default(), word);
        self.trees.iter().any(|tree| within(&place, tree)) || self.scratch(&place)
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
