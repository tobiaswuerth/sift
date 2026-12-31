use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub struct Survey {
    postings: AtomicU64,
    scored: AtomicU64,
    bytes: AtomicU64,
    copied: AtomicU64,
    ranges: AtomicU64,
    pointers: AtomicU64,
    reads: AtomicU64,
    centres: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Surveyed {
    pub postings: u64,
    pub scored: u64,
    pub bytes: u64,
    pub copied: u64,
    pub ranges: u64,
    pub pointers: u64,
    pub reads: u64,
    pub centres: u64,
}

impl Survey {
    pub fn add_postings(&self, count: u64) {
        self.postings.fetch_add(count, Ordering::SeqCst);
    }

    pub fn note_score(&self, count: u64) {
        self.scored.fetch_add(count, Ordering::SeqCst);
    }

    pub fn add_bytes(&self, count: u64) {
        self.bytes.fetch_add(count, Ordering::SeqCst);
    }

    pub(crate) fn note_copy(&self, count: u64) {
        self.copied.fetch_add(count, Ordering::SeqCst);
    }

    pub fn add_ranges(&self, count: u64) {
        self.ranges.fetch_add(count, Ordering::SeqCst);
    }

    pub(crate) fn note_read(&self) {
        self.reads.fetch_add(1, Ordering::SeqCst);
    }

    pub fn note_pointer(&self) {
        self.pointers.fetch_add(1, Ordering::SeqCst);
    }

    pub fn add_centres(&self, count: u64) {
        self.centres.fetch_add(count, Ordering::SeqCst);
    }

    #[must_use]
    pub fn surveyed(&self) -> Surveyed {
        Surveyed {
            postings: self.postings.load(Ordering::SeqCst),
            scored: self.scored.load(Ordering::SeqCst),
            bytes: self.bytes.load(Ordering::SeqCst),
            copied: self.copied.load(Ordering::SeqCst),
            ranges: self.ranges.load(Ordering::SeqCst),
            pointers: self.pointers.load(Ordering::SeqCst),
            reads: self.reads.load(Ordering::SeqCst),
            centres: self.centres.load(Ordering::SeqCst),
        }
    }
}
