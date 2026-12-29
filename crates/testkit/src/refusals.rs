use std::collections::BTreeMap;
use std::path::Path;

use sift_store::failure::Failure;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FileUse {
    Read,
    Change,
    Removal,
}

struct Refusing {
    name: String,
    why: Option<Failure>,
}

#[derive(Default)]
pub(crate) struct Refusals {
    next: BTreeMap<FileUse, Refusing>,
}

pub(crate) fn refusal(at: FileUse, path: &Path) -> Failure {
    let refused = if at == FileUse::Read { "read" } else { "write" };
    Failure::Refused { path: path.to_owned(), reason: format!("the fake files refused this {refused}") }
}

impl Refusals {
    pub(crate) fn note(&mut self, at: FileUse, name: &str, why: Option<Failure>) {
        self.next.insert(at, Refusing { name: name.to_owned(), why });
    }

    pub(crate) fn check(&mut self, at: FileUse, path: &Path) -> Result<(), Failure> {
        if !self.next.get(&at).is_some_and(|next| path.to_string_lossy().contains(&next.name)) {
            return Ok(());
        }
        let why = self.next.remove(&at).and_then(|next| next.why);
        Err(why.unwrap_or_else(|| refusal(at, path)))
    }
}
