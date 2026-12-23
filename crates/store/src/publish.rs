use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_core::wire::Damaged;

use crate::failure::Failure;
use crate::files::{Files, Io};
use crate::manifest::{Manifest, name};

const PREFIX: &str = "MANIFEST-";
const LOOKS: usize = 3;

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
    let mut found = standing(io, folder);
    for _ in 1..LOOKS {
        if !matches!(found, Err(Failure::Missing(_))) {
            break;
        }
        found = standing(io, folder);
    }
    found
}

fn standing(io: Io<'_>, folder: &Path) -> Result<Manifest, Failure> {
    let mut unusable: Vec<PathBuf> = Vec::new();
    for number in numbered(&io.files.list(folder)?) {
        let path = folder.join(name(number));
        match manifest_at(io, &path)? {
            Some(manifest) if manifest.number == number => return Ok(manifest),
            Some(_) | None => unusable.push(path),
        }
    }
    unusable.into_iter().next().map_or_else(|| Ok(Manifest::default()), |path| Err(Failure::Damaged(path)))
}

fn manifest_at(io: Io<'_>, path: &Path) -> Result<Option<Manifest>, Failure> {
    match io.whole(path) {
        Ok(bytes) => match Manifest::decode(&bytes) {
            Ok(manifest) => Ok(Some(manifest)),
            Err(Damaged) => Ok(None),
        },
        Err(Failure::Damaged(_)) => Ok(None),
        Err(failure) => Err(failure),
    }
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

#[must_use]
pub struct Linked<'a> {
    files: &'a dyn Files,
    folder: &'a Path,
    draft: PathBuf,
}

impl Linked<'_> {
    pub fn settle(self) -> Result<(), Failure> {
        self.files.settle(self.folder)?;
        cleared(self.files, &self.draft).map(drop)
    }
}

pub fn publish<'a>(files: &'a dyn Files, folder: &'a Path, manifest: &Manifest) -> Result<Linked<'a>, Failure> {
    let (draft, bytes) = (drafted(folder, &name(manifest.number)), manifest.encode());
    match files.write(&draft, &bytes) {
        Err(Failure::Exists(_)) => {
            files.remove(&draft)?;
            files.write(&draft, &bytes)?;
        }
        written => written?,
    }
    files.link(&draft, &folder.join(name(manifest.number)))?;
    Ok(Linked { files, folder, draft })
}

pub fn sweep(files: &dyn Files, folder: &Path, named: &BTreeSet<String>, subs: &[&str]) -> Result<(), Failure> {
    for sub in subs {
        let mut all = true;
        for name in files.list(&folder.join(sub))?.iter().filter(|name| unnamed(sub, name, named)) {
            all &= cleared(files, &folder.join(sub).join(name))?;
        }
        if sub.is_empty() && !all {
            break;
        }
    }
    Ok(())
}

fn unnamed(sub: &str, listed: &str, named: &BTreeSet<String>) -> bool {
    if !sub.is_empty() {
        return !named.contains(&format!("{sub}/{listed}"));
    }
    let newest_named = named.iter().filter_map(|name| number(name)).max();
    listed.starts_with(PREFIX) && !named.contains(listed) && !newer(listed, newest_named)
}

pub fn cleared(files: &dyn Files, path: &Path) -> Result<bool, Failure> {
    match files.kept().map_or_else(|| files.remove(path), |kept| kept.remove_now(path)) {
        Err(Failure::Barred { .. }) => Ok(false),
        removed => removed.map(|()| true),
    }
}

fn newer(listed: &str, than: Option<u64>) -> bool {
    number(listed).is_some_and(|number| than.is_none_or(|than| number > than))
}
