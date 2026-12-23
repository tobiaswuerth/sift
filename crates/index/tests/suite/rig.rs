use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::help::{Alone, Helpers};
use sift_core::markup::markdown;
use sift_core::num::far;
use sift_core::passages::Policy;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_index::lex::{LexWriter, Row, write_lex};
use sift_index::probe::{RESCORED, chosen, guessed, leading, ranked, reach};
use sift_index::rows::Rows;
use sift_index::scan::{Nearest, Sought, rescored, scanned};
use sift_index::segment::{Derived, built};
use sift_index::texts::Texts;
use sift_index::vectors::Vectors;
use sift_index::words::Words;
use sift_store::cache::Cache;
use sift_store::container::{Container, Imprint, Packed, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{Segment, lex_name, text_name};
use sift_store::spool::Spool;
use sift_testkit::clock::Still;
use sift_testkit::kit::drafted;
use sift_testkit::memory::Memory;

pub(crate) type Tested = Result<(), Box<dyn Error>>;
pub(crate) type SectionList = Vec<(String, Vec<u8>)>;

pub(crate) const FOLDER: &str = "store";
pub(crate) const TEXT_TAGS: [&str; 9] =
    ["counts", "contents", "frame-index", "frames", "marks", "fields", "by-hash", "hash-heads", "hash-sieve"];
pub(crate) const LEX_TAGS: [&str; 11] = [
    "rows",
    "hits",
    "heads",
    "terms",
    "term-heads",
    "row-heads",
    "counts",
    "by-key",
    "key-heads",
    "key-sieve",
    "columns",
];

pub(crate) struct Rig {
    pub(crate) files: Arc<Memory>,
    pub(crate) clock: Arc<Still>,
    pub(crate) cache: Cache,
}

impl Rig {
    pub(crate) fn new() -> Self {
        let clock = Arc::new(Still::default());
        let timing: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
        Self::over(Arc::new(Memory::from(timing)))
    }

    pub(crate) fn over(files: Arc<Memory>) -> Self {
        Self { files, clock: Arc::new(Still::default()), cache: Cache::new(0) }
    }

    pub(crate) fn io(&self) -> Io<'_> {
        let deadline = Deadline::within(self.clock.as_ref(), Duration::from_secs(60));
        Io { files: self.files.as_ref(), cache: &self.cache, deadline }
    }

    pub(crate) fn collection(&self) -> Result<Collection, Failure> {
        self.helped(Arc::new(Alone))
    }

    pub(crate) fn helped(&self, helpers: Arc<dyn Helpers>) -> Result<Collection, Failure> {
        let files: Arc<dyn Files> = Arc::<Memory>::clone(&self.files);
        let clock: Arc<dyn Clock> = Arc::<Still>::clone(&self.clock);
        Collection::open(files, clock, Path::new(FOLDER), helpers)
    }

    pub(crate) fn lexed(&self, path: &str, rows: Vec<Row>) -> Result<(), Failure> {
        let spool = |tag: &str| Spool::new(self.files.as_ref(), PathBuf::from(format!("{path}.{tag}")));
        let draft = self.files.create(Path::new(path))?;
        write_lex(
            LexWriter::begin(draft, [spool("heads"), spool("terms"), spool("place-rows")], self.io().deadline)?,
            rows,
        )?;
        Ok(())
    }

    pub(crate) fn opened(&self, path: &str) -> Result<(Rows, Words), Failure> {
        let container = Arc::new(Container::open(self.io(), Path::new(path))?);
        Ok((Rows::open(self.io(), Arc::clone(&container))?, Words::open(self.io(), container)?))
    }

    pub(crate) fn sections(&self, path: &str, tags: &[&str]) -> Result<Vec<(String, Vec<u8>)>, Failure> {
        let container = Container::open(self.io(), Path::new(path))?;
        tags.iter().map(|tag| Ok(((*tag).to_owned(), container.whole(self.io(), tag)?))).collect()
    }

    pub(crate) fn written(&self, path: &str, sections: &[(String, Vec<u8>)]) -> Result<(), Failure> {
        let borrowed: Vec<Tagged<'_>> = sections.iter().map(|(tag, bytes)| Tagged { tag, bytes }).collect();
        self.files.write(Path::new(path), &packed(&borrowed).bytes)
    }

    pub(crate) fn texts(&self, id: u64) -> Result<Texts, Failure> {
        Texts::open(self.io(), &text_path(id))
    }
}

pub(crate) fn text_path(id: u64) -> PathBuf {
    Path::new(FOLDER).join(text_name(id))
}

pub(crate) fn lex_path(id: u64) -> PathBuf {
    Path::new(FOLDER).join(lex_name(id))
}

pub(crate) fn derive(text: &str) -> Derived {
    drafted(ContentHash::of(text.as_bytes()), markdown(text), &[], Policy::STANDARD)
}

pub(crate) fn segment(collection: &Collection, texts: &[&str]) -> Result<Segment, Failure> {
    built(collection, collection.fresh(), texts.iter().map(|text| derive(text)).collect())
}

pub(crate) fn raw(bytes: &[u8]) -> Packed {
    Packed { bytes: bytes.to_vec(), imprint: Imprint::default() }
}

pub(crate) fn nearest(
    io: Io<'_>,
    vectors: &Vectors,
    sought: &Sought<'_>,
    late: &mut dyn FnMut() -> bool,
) -> Result<Nearest, Failure> {
    if vectors.clustering().clusters == 0 {
        return scanned(io, vectors, sought, late);
    }
    let passing = vectors.rows().saturating_sub(sought.barred.count());
    let entries = reach(u64::from(vectors.rows()), u64::from(passing));
    let all = 0..far(u64::from(vectors.clustering().clusters));
    let ranking = ranked(io, vectors, sought.query, &all, entries)?;
    let clusters = chosen(&[&ranking], entries).pop().unwrap_or_default();
    let wide = Sought { keep: RESCORED, ..*sought };
    let guessed = guessed(io, vectors, &wide, &clusters, late)?;
    let rows = leading(&[&guessed.found], RESCORED).pop().unwrap_or_default();
    let mut found = rescored(io, vectors, sought.query, &rows)?;
    found.truncate(sought.keep);
    Ok(Nearest { found, whole: guessed.whole })
}
