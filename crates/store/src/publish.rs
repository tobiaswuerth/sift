use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_core::wire::Damaged;

use crate::failure::Failure;
use crate::files::{Files, Io};
use crate::manifest::{Manifest, name};

const PREFIX: &str = "MANIFEST-";

fn numbered(names: &[String]) -> Vec<u64> {
    let mut numbers: Vec<u64> = names.iter().filter_map(|listed| number(listed)).collect();
    numbers.sort_unstable_by(|one, other| other.cmp(one));
    numbers
}

fn number(listed: &str) -> Option<u64> {
    let digits = listed.strip_prefix(PREFIX)?;
    let number = digits.bytes().try_fold(0_u64, |number, byte| {
        let digit = byte.checked_sub(b'0').filter(|digit| *digit <= 9)?;
        number.checked_mul(10)?.checked_add(u64::from(digit))
    })?;
    (name(number) == listed).then_some(number)
}

pub fn newest(io: Io<'_>, folder: &Path) -> Result<Manifest, Failure> {
    let mut unusable: Vec<PathBuf> = Vec::new();
    for number in numbered(&io.files.list(folder)?) {
        let path = folder.join(name(number));
        match Manifest::decode(&io.whole(&path)?) {
            Ok(manifest) if manifest.number == number => return Ok(manifest),
            Ok(_) | Err(Damaged) => unusable.push(path),
        }
    }
    unusable.into_iter().next().map_or_else(|| Ok(Manifest::default()), |path| Err(Failure::Damaged(path)))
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
            let ours = !sub.is_empty() || name.starts_with(PREFIX);
            if ours && !named.contains(&known) {
                files.remove(&folder.join(sub).join(&name))?;
            }
        }
    }
    Ok(())
}
