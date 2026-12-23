use std::sync::Mutex;
use std::time::Duration;

use sift_core::fields::{PAGES_WITHOUT_TEXT, counted};
use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_index::contents::Content;
use sift_index::snapshot::{Part, Snapshot, vectorless};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_sync::numberless::NO_VECTOR;
use sift_sync::report::Skipped;

use crate::reply::{MOST_WITHOUT_VECTOR_NAMED, Textless, TextlessDocument, WithoutVector};

pub(crate) const SURVEY_SPAN: Duration = Duration::from_millis(250);
const SURVEY_STRIDE: u32 = 256;
const PAGES: &str = "pages";

#[derive(Default)]
struct Reached {
    manifest: u64,
    part: usize,
    content: u32,
    moved: bool,
    found: Textless,
}

#[derive(Default)]
pub(crate) struct PageSurvey {
    reached: Mutex<Reached>,
}

pub(crate) struct Looking<'a> {
    pub(crate) clock: &'a dyn Clock,
    pub(crate) reading: Deadline,
    pub(crate) until: Deadline,
}

impl PageSurvey {
    pub(crate) fn textless(&self, collection: &Collection, looking: &Looking<'_>) -> Textless {
        let snapshot = collection.snapshot();
        let manifest = snapshot.manifest().number;
        let mut reached = locked(&self.reached);
        if reached.manifest != manifest {
            *reached = Reached { manifest, ..Reached::default() };
        }
        reached.moved = false;
        let walked = reached.walk(&snapshot, collection.io(looking.reading), looking);
        reached.found.fault = walked.err().map(|failure| failure.to_string());
        reached.found.clone()
    }
}

impl Reached {
    fn walk(&mut self, snapshot: &Snapshot, io: Io<'_>, looking: &Looking<'_>) -> Result<(), Failure> {
        while let Some(part) = snapshot.parts().get(self.part) {
            if !self.cross(snapshot, part, io, looking)? {
                return Ok(());
            }
            self.part = self.part.saturating_add(1);
            self.content = 0;
        }
        self.found.whole = true;
        Ok(())
    }

    fn cross(&mut self, snapshot: &Snapshot, part: &Part, io: Io<'_>, looking: &Looking<'_>) -> Result<bool, Failure> {
        let count = part.opened.texts.hashes().count();
        while self.content < count {
            if self.moved && self.content.is_multiple_of(SURVEY_STRIDE) && looking.until.passed(looking.clock) {
                return Ok(false);
            }
            textless(snapshot, part, io, self.content)?.into_iter().for_each(|document| self.found.note(document));
            self.content = self.content.saturating_add(1);
            self.moved = true;
        }
        Ok(true)
    }
}

fn textless(snapshot: &Snapshot, part: &Part, io: Io<'_>, number: u32) -> Result<Vec<TextlessDocument>, Failure> {
    let texts = &part.opened.texts;
    let Some(content) = texts.content(io, number)?.filter(|content| telling(part, content)) else {
        return Ok(Vec::new());
    };
    let fields = texts.fields(io, &content)?;
    let without = counted(&fields, PAGES_WITHOUT_TEXT);
    if without == 0 {
        return Ok(Vec::new());
    }
    let pages = counted(&fields, PAGES).max(without);
    let holders = snapshot.catalog().holders(io, &content.hash, usize::MAX)?;
    Ok(holders.into_iter().map(|path| TextlessDocument { path, pages, without }).collect())
}

pub(crate) fn without_vector(snapshot: &Snapshot, io: Io<'_>) -> WithoutVector {
    let mut found = WithoutVector::default();
    found.fault = name_holders(&mut found, snapshot, io).err().map(|failure| failure.to_string());
    found
}

fn name_holders(found: &mut WithoutVector, snapshot: &Snapshot, io: Io<'_>) -> Result<(), Failure> {
    let mut before = None;
    let rows = snapshot.parts().iter().flat_map(|part| vectorless(part).map(move |row| (part, row)));
    for (part, row) in rows {
        let left = MOST_WITHOUT_VECTOR_NAMED.saturating_sub(found.named.len());
        if left == 0 {
            return Ok(());
        }
        let Some(document) = part.opened.document(io, row)? else { continue };
        if before.replace(document) == Some(document) {
            continue;
        }
        let holders = snapshot.catalog().holders(io, &document, left)?;
        found.named.extend(holders.into_iter().map(|path| Skipped { path, reason: NO_VECTOR.to_owned() }));
    }
    Ok(())
}

fn telling(part: &Part, content: &Content) -> bool {
    let textless = content.lines == 0;
    let mixed = || part.opened.rows.columns().holds(PAGES_WITHOUT_TEXT);
    !content.fields.is_empty() && (textless || mixed())
}
