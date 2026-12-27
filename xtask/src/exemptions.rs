use std::cmp::Ordering;

use crate::audits::{NO_SENTENCE, Reviewed, sentence};
use crate::census::Dependency;

pub const RECORDED: usize = 33;
pub const TRUSTED: usize = 79;
pub const LOWERED: &str = "holds a `policy`, which can lower what a crate is held to: remove it";
pub const WILDCARD: &str = "holds wildcard audits, which approve every release of a publisher unread: remove them";
pub const MORE: &str = "the number only falls: read the crate and record an audit, or leave the crate out";
pub const FEWER_TRUSTED: &str = "lower TRUSTED in xtask/src/exemptions.rs to it, so that the number cannot rise again";
pub const FEWER: &str = "lower RECORDED in xtask/src/exemptions.rs to it, so that the number cannot rise again";
pub const UNTOLD: &str = "that runs while sift is built: say in its note what of it was read (`Read: ...`) and what was not (`Not read: ...`)";
pub const DEPARTED: &str = "is no crate of the lockfile any more: remove the exemption";
const READ: &str = "Read:";
const LEFT: &str = "Not read:";

fn whole(notes: &str) -> bool {
    let sides = notes.split_once(READ).and_then(|(_, rest)| rest.split_once(LEFT));
    sides.is_some_and(|(read, left)| !read.trim().is_empty() && !left.trim().is_empty())
}

fn untold(entry: &Reviewed, dependency: &Dependency) -> Option<String> {
    let kinds = [(dependency.script, "has a", "build script"), (dependency.compiled, "is a", "macro")];
    let missed =
        kinds.into_iter().find(|(runs, _, kind)| *runs && !(whole(&entry.notes) && entry.notes.contains(kind)));
    missed.map(|(_, verb, kind)| format!("{verb} {kind} {UNTOLD}"))
}

#[must_use]
pub fn advised(found: usize, recorded: usize, fewer: &'static str) -> Option<&'static str> {
    match found.cmp(&recorded) {
        Ordering::Greater => Some(MORE),
        Ordering::Less => Some(fewer),
        Ordering::Equal => None,
    }
}

fn counted(exempted: usize, recorded: usize) -> Option<String> {
    let advice = advised(exempted, recorded, FEWER)?;
    Some(format!("{exempted} crates are exempted and {recorded} is recorded: {advice}"))
}

#[must_use]
pub fn judged(exempted: &[Reviewed], dependencies: &[Dependency], recorded: usize) -> Vec<String> {
    let mut found: Vec<String> = counted(exempted.len(), recorded).into_iter().collect();
    for entry in exempted {
        let own = dependencies.iter().find(|own| own.name == entry.name && own.version == entry.version);
        let missed = [
            (!sentence(&entry.notes)).then(|| NO_SENTENCE.to_owned()),
            own.map_or_else(|| Some(DEPARTED.to_owned()), |own| untold(entry, own)),
        ];
        let named = |said: String| format!("exemptions.{} {} {said}", entry.name, entry.version);
        found.extend(missed.into_iter().flatten().map(named));
    }
    found
}
