use std::collections::BTreeSet;

use sift_core::num::wide;

use crate::report::Skipped;

pub const MOST_NUMBERLESS: usize = 100;
const REASON: &str = "the model gave no vector for a passage: words still find it, meaning does not";

#[derive(Clone, Default)]
pub(crate) struct Numberless {
    pub(crate) count: u64,
    pub(crate) files: BTreeSet<Skipped>,
}

impl Numberless {
    pub(crate) fn admitted(&mut self, holder: Option<String>) -> bool {
        let admitted = self.count < wide(MOST_NUMBERLESS);
        if admitted {
            self.count = self.count.saturating_add(1);
            self.files.extend(holder.map(|path| Skipped { path, reason: REASON.to_owned() }));
        }
        admitted
    }
}
