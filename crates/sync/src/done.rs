use std::collections::{BTreeMap, HashSet};

use sift_core::hash::ContentHash;
use sift_store::catalog::Entry;
use sift_store::hold_changes::WrittenHolds;
use sift_store::holds::PagesDrawn;
use sift_store::manifest::Segment;

use crate::rows_noted::RowsNoted;
use crate::work::Ready;

#[derive(Default)]
pub(crate) struct Done {
    pub(crate) sealed: Vec<Segment>,
    pub(crate) entries: RowsNoted,
    pub(crate) finals: Vec<Entry>,
    pub(crate) holds: Vec<WrittenHolds>,
    pub(crate) containers: BTreeMap<String, Entry>,
    pub(crate) drawn: BTreeMap<ContentHash, PagesDrawn>,
    pub(crate) doubted: HashSet<String>,
}

pub(crate) fn list_pages(done: &mut Done, pages: PagesDrawn) {
    if let Some(earlier) = done.drawn.get_mut(&pages.document.content) {
        earlier.extend(pages);
    } else {
        done.drawn.insert(pages.document.content, pages);
    }
}

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) ready: Vec<Ready>,
    pub(crate) rows: usize,
    pub(crate) bytes: u64,
}
