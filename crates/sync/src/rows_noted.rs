use std::collections::BTreeMap;

use sift_store::catalog::Entry;

#[derive(Default)]
pub(crate) struct RowsNoted {
    rows: BTreeMap<String, Entry>,
}

impl RowsNoted {
    pub(crate) fn note(&mut self, entry: Entry) {
        self.rows.insert(entry.path.clone(), entry);
    }

    pub(crate) fn note_older(&mut self, entry: Entry) {
        self.rows.entry(entry.path.clone()).or_insert(entry);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.rows.values()
    }

    pub(crate) fn into_rows(self) -> impl Iterator<Item = Entry> {
        self.rows.into_values()
    }
}

impl Extend<Entry> for RowsNoted {
    fn extend<T: IntoIterator<Item = Entry>>(&mut self, iter: T) {
        iter.into_iter().for_each(|entry| self.note(entry));
    }
}
