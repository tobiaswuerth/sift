use std::collections::HashSet;
use std::sync::Mutex;

use sift_core::held::locked;
use sift_store::catalog::Entry;

use crate::within::file_of;

#[derive(Default)]
pub(crate) struct SparedPrefixes {
    prefixes: Mutex<HashSet<String>>,
}

impl SparedPrefixes {
    pub(crate) fn keep_under(&self, prefix: &str) {
        locked(&self.prefixes).insert(prefix.to_owned());
    }

    pub(crate) fn prefixes(&self) -> Vec<String> {
        locked(&self.prefixes).iter().cloned().collect()
    }

    pub(crate) fn keeps(&self, entry: &Entry) -> bool {
        let (prefixes, file) = (locked(&self.prefixes), file_of(entry));
        let folders = file.match_indices('/').filter_map(|(place, _)| file.get(..=place));
        let own = entry.path.get(..=file.len());
        std::iter::once("").chain(folders).chain(own).any(|prefix| prefixes.contains(prefix))
    }
}
