use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::failure::Failure;
use crate::files::{Files, Io};
use crate::manifest::{Manifest, name};

pub fn newest(io: Io<'_>, folder: &Path) -> Result<Manifest, Failure> {
    let names = io.files.list(folder)?;
    let numbered = names.iter().filter_map(|name| name.strip_prefix("MANIFEST-")?.parse().ok());
    let mut numbers: Vec<u64> = numbered.collect();
    numbers.sort_unstable_by(|one, other| other.cmp(one));
    for number in &numbers {
        let bytes = io.whole(&folder.join(name(*number)))?;
        if let Ok(manifest) = Manifest::decode(&bytes)
            && manifest.number == *number
        {
            return Ok(manifest);
        }
    }
    let damaged = numbers.first().map(|newest| Failure::Damaged(folder.join(name(*newest))));
    damaged.map_or_else(|| Ok(Manifest::default()), Err)
}

#[must_use]
pub fn drafted(folder: &Path, name: &str) -> PathBuf {
    folder.join("tmp").join(name.replace('/', "-"))
}

pub fn place(files: &dyn Files, folder: &Path, name: &str, bytes: &[u8]) -> Result<(), Failure> {
    files.write(&drafted(folder, name), bytes)?;
    promote(files, folder, name)
}

pub fn promote(files: &dyn Files, folder: &Path, name: &str) -> Result<(), Failure> {
    let target = folder.join(name);
    files.rename(&drafted(folder, name), &target)?;
    files.settle(target.parent().unwrap_or(folder))
}

pub fn publish(files: &dyn Files, folder: &Path, manifest: &Manifest) -> Result<(), Failure> {
    let draft = folder.join("tmp").join(name(manifest.number));
    files.write(&draft, &manifest.encode())?;
    files.link(&draft, &folder.join(name(manifest.number)))?;
    files.settle(folder)?;
    files.remove(&draft)
}

pub fn sweep(files: &dyn Files, folder: &Path, named: &BTreeSet<String>, subs: &[&str]) -> Result<(), Failure> {
    for sub in subs {
        for name in files.list(&folder.join(sub))? {
            let known = if sub.is_empty() { name.clone() } else { format!("{sub}/{name}") };
            let ours = !sub.is_empty() || name.starts_with("MANIFEST-");
            if ours && !named.contains(&known) {
                files.remove(&folder.join(sub).join(&name))?;
            }
        }
    }
    Ok(())
}
