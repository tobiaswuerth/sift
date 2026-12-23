use std::collections::HashMap;
use std::sync::Mutex;

use sift_core::held::locked;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    Content,
    Address,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Gap {
    pub(crate) place: u64,
    pub(crate) reason: String,
    pub(crate) cause: Cause,
}

pub(crate) struct Lacking {
    first: Gap,
    count: u64,
    contested: bool,
}

impl Lacking {
    fn of(gap: Gap) -> Self {
        Self { contested: gap.cause == Cause::Address, count: 1, first: gap }
    }

    fn with(self, other: Self) -> Self {
        Self {
            first: self.first.min(other.first),
            count: self.count.saturating_add(other.count),
            contested: self.contested || other.contested,
        }
    }

    pub(crate) const fn contested(&self) -> bool {
        self.contested
    }

    pub(crate) fn told(self) -> String {
        if self.count < 2 {
            return self.first.reason;
        }
        format!("{}; {} refusals in this file", self.first.reason, self.count)
    }
}

#[derive(Default)]
pub(crate) struct Gaps {
    files: Mutex<HashMap<String, Lacking>>,
}

impl Gaps {
    pub(crate) fn add(&self, file: &str, gap: Gap) {
        let mut files = locked(&self.files);
        let next = Lacking::of(gap);
        let all = match files.remove(file) {
            Some(before) => before.with(next),
            None => next,
        };
        files.insert(file.to_owned(), all);
    }

    pub(crate) fn take(&self, file: &str) -> Option<Lacking> {
        locked(&self.files).remove(file)
    }
}
