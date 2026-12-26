use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::files::walked;

pub struct Source {
    pub path: String,
    pub lines: Vec<String>,
}

impl Source {
    #[must_use]
    pub fn test(&self) -> bool {
        self.within().starts_with("tests/")
    }

    #[must_use]
    pub fn within(&self) -> &str {
        self.path.get(self.package().len().saturating_add(1)..).unwrap_or_default()
    }

    #[must_use]
    pub fn support(&self) -> bool {
        self.path.starts_with("crates/testkit/")
    }

    #[must_use]
    pub fn package(&self) -> String {
        let depth = if self.path.starts_with("crates/") { 2 } else { 1 };
        self.path.split('/').take(depth).collect::<Vec<_>>().join("/")
    }
}

const TREE_MARK: &str = "xtask/Cargo.toml";

#[must_use]
pub fn tree(stand: &Path) -> Option<&Path> {
    stand.ancestors().find(|folder| folder.join(TREE_MARK).is_file())
}

#[must_use]
pub fn lexical(path: &Path) -> PathBuf {
    let mut kept = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(kept.pop()),
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => kept.push(part),
        }
    }
    kept
}

pub fn read(root: &Path) -> io::Result<Vec<Source>> {
    let mut found = Vec::new();
    for top in ["crates", "xtask"] {
        let rust = |path: &String| Path::new(path).extension().is_some_and(|end| end.eq_ignore_ascii_case("rs"));
        for path in walked(root, top)?.into_iter().filter(rust) {
            let text = fs::read_to_string(root.join(&path));
            let text = text.map_err(|error| io::Error::new(error.kind(), format!("{path}: {error}")))?;
            let lines = text.lines().map(str::to_owned).collect();
            found.push(Source { path, lines });
        }
    }
    Ok(found)
}
