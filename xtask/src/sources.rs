use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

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
        gather(root, &root.join(top), &mut found)?;
    }
    found.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(found)
}

fn gather(root: &Path, folder: &Path, found: &mut Vec<Source>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            gather(root, &path, found)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let lines = fs::read_to_string(&path)?.lines().map(str::to_owned).collect();
            let relative = path.strip_prefix(root).unwrap_or(&path);
            found.push(Source { path: relative.to_string_lossy().replace('\\', "/"), lines });
        }
    }
    Ok(())
}
