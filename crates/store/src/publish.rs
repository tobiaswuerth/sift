use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_core::wire::Damaged;

use crate::disk::BESIDE;
use crate::failure::Failure;
use crate::files::{Files, Io};
use crate::manifest::{FORMAT, Manifest, name};

const PREFIX: &str = "MANIFEST-";
const LOOKS: usize = 3;
const DATA_FOLDERS: [&str; 4] = ["seg", "catalog", "pages", "held"];
const MARKS: [&str; 2] = ["LOCK", "seg"];

fn numbered(names: &[String]) -> Vec<u64> {
    let mut numbers: Vec<u64> = names.iter().filter_map(|listed| number(listed)).collect();
    numbers.sort_unstable_by(|one, other| other.cmp(one));
    numbers
}

fn number(listed: &str) -> Option<u64> {
    let number = counted(listed.strip_prefix(PREFIX)?)?;
    (name(number) == listed).then_some(number)
}

fn counted(digits: &str) -> Option<u64> {
    digits.bytes().try_fold(0_u64, |number, byte| {
        let digit = byte.checked_sub(b'0').filter(|digit| *digit <= 9)?;
        number.checked_mul(10)?.checked_add(u64::from(digit))
    })
}

#[must_use]
pub fn of_a_store(listed: &str) -> bool {
    listed.starts_with(PREFIX) || MARKS.contains(&listed)
}

#[derive(Default)]
struct Discovery {
    whole: Option<Manifest>,
    unusable: Option<u64>,
}

fn discovered(io: Io<'_>, folder: &Path) -> Result<Discovery, Failure> {
    let mut unusable = None;
    for number in numbered(&io.files.list(folder)?) {
        match manifest_at(io, &folder.join(name(number)))? {
            Some(manifest) if manifest.number == number => return Ok(Discovery { whole: Some(manifest), unusable }),
            Some(_) | None => unusable = unusable.or(Some(number)),
        }
    }
    Ok(Discovery { whole: None, unusable })
}

fn settled(io: Io<'_>, folder: &Path) -> Result<Discovery, Failure> {
    let unsettled = |looked: &Result<Discovery, Failure>| match looked {
        Ok(looked) => looked.unusable.is_some(),
        Err(failure) => matches!(failure, Failure::Missing(_)),
    };
    let mut looked = discovered(io, folder);
    for _ in 1..LOOKS {
        if !unsettled(&looked) {
            break;
        }
        looked = discovered(io, folder);
    }
    looked
}

pub fn newest(io: Io<'_>, folder: &Path) -> Result<Manifest, Failure> {
    let Resumed { manifest, lost } = resumed(io, folder)?;
    lost.map_or(Ok(manifest), Err)
}

pub struct Resumed {
    pub manifest: Manifest,
    pub lost: Option<Failure>,
}

pub fn resumed(io: Io<'_>, folder: &Path) -> Result<Resumed, Failure> {
    let Discovery { whole, unusable } = settled(io, folder)?;
    if let Some(manifest) = whole {
        return Ok(Resumed { manifest, lost: None });
    }
    let lost = unusable.map(|number| Failure::Damaged(folder.join(name(number))));
    let used = highest(io.files, folder)?;
    let lacking = lost.is_some() || used.is_some();
    let (number, next) = (unusable.unwrap_or(0), used.map_or(0, |used| used.saturating_add(1)));
    let format = if lost.is_some() { FORMAT } else { 0 };
    let manifest = Manifest { number, next, format, lacking, ..Manifest::default() };
    Ok(Resumed { manifest, lost })
}

fn highest(files: &dyn Files, folder: &Path) -> Result<Option<u64>, Failure> {
    let mut highest = None;
    for sub in DATA_FOLDERS {
        for listed in files.list(&folder.join(sub))? {
            let numbers = listed.split(|sign: char| !sign.is_ascii_digit()).filter(|digits| !digits.is_empty());
            highest = highest.max(numbers.filter_map(counted).max()).or(Some(0));
        }
    }
    Ok(highest)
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
    let probe = Path::new(listed).extension().is_some_and(|ending| ending == BESIDE);
    probe || listed.starts_with(PREFIX) && !named.contains(listed) && !newer(listed, newest_named)
}

pub fn cleared(files: &dyn Files, path: &Path) -> Result<bool, Failure> {
    match files.kept().map_or_else(|| files.remove(path), |kept| kept.remove_now(path)) {
        Err(Failure::Barred { .. }) => Ok(false),
        Err(Failure::Missing(_)) => Ok(true),
        removed => removed.map(|()| true),
    }
}

fn newer(listed: &str, than: Option<u64>) -> bool {
    number(listed).is_some_and(|number| than.is_none_or(|than| number > than))
}
