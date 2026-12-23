use std::sync::Mutex;
use std::time::Duration;

use sift_core::fields::{PAGES_UNREAD, PAGES_WITHOUT_TEXT, UNREAD_CAUSE, counted};
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_index::contents::Content;
use sift_index::snapshot::{Part, Snapshot};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::reply::{Textless, TextlessDocument, UnreadDocument, UnreadPages};

pub(crate) const SURVEY_SPAN: Duration = Duration::from_millis(250);
const SURVEY_STRIDE: u32 = 256;
const PAGES: &str = "pages";

#[derive(Clone, Default)]
pub(crate) struct PagesFound {
    pub(crate) textless: Textless,
    pub(crate) unread: UnreadPages,
}

struct PageGap {
    content: ContentHash,
    pages: u64,
    without: u64,
    unread: u64,
    cause: String,
}

#[derive(Default)]
struct Reached {
    manifest: u64,
    part: usize,
    content: u32,
    moved: bool,
    found: PagesFound,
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
    pub(crate) fn look(&self, collection: &Collection, looking: &Looking<'_>) -> PagesFound {
        let snapshot = collection.snapshot();
        let manifest = snapshot.manifest().number;
        let mut reached = locked(&self.reached);
        if reached.manifest != manifest {
            *reached = Reached { manifest, ..Reached::default() };
        }
        reached.moved = false;
        let walked = reached.walk(&snapshot, collection.io(looking.reading), looking);
        let fault = walked.err().map(|failure| failure.to_string());
        reached.found.textless.fault.clone_from(&fault);
        reached.found.unread.fault = fault;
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
        self.found.textless.whole = true;
        self.found.unread.whole = true;
        Ok(())
    }

    fn cross(&mut self, snapshot: &Snapshot, part: &Part, io: Io<'_>, looking: &Looking<'_>) -> Result<bool, Failure> {
        let count = part.opened.texts.hashes().count();
        while self.content < count {
            if self.moved && self.content.is_multiple_of(SURVEY_STRIDE) && looking.until.passed(looking.clock) {
                return Ok(false);
            }
            if let Some(gap) = gap(part, io, self.content)? {
                let holders = snapshot.catalog().holders(io, &gap.content, usize::MAX)?;
                self.found.note(holders, &gap);
            }
            self.content = self.content.saturating_add(1);
            self.moved = true;
        }
        Ok(true)
    }
}

impl PagesFound {
    fn note(&mut self, holders: Vec<String>, gap: &PageGap) {
        let PageGap { pages, without, unread, ref cause, .. } = *gap;
        for path in holders {
            if without > 0 {
                let document = TextlessDocument { path: path.clone(), pages: pages.max(without), without };
                self.textless.note(document, without);
            }
            if unread > 0 {
                let document = UnreadDocument { path, pages: pages.max(unread), unread, cause: cause.clone() };
                self.unread.note(document, unread);
            }
        }
    }
}

fn gap(part: &Part, io: Io<'_>, number: u32) -> Result<Option<PageGap>, Failure> {
    let texts = &part.opened.texts;
    let Some(content) = texts.content(io, number)?.filter(|content| telling(part, content)) else {
        return Ok(None);
    };
    let fields = texts.fields(io, &content)?;
    let cause = fields.iter().find(|field| field.name == UNREAD_CAUSE).map(|field| field.value.clone());
    let numbers = [PAGES, PAGES_WITHOUT_TEXT, PAGES_UNREAD].map(|name| counted(&fields, name));
    let [pages, without, unread] = numbers;
    let found = PageGap { content: content.hash, pages, without, unread, cause: cause.unwrap_or_default() };
    Ok(Some(found).filter(|found| found.without > 0 || found.unread > 0))
}

fn telling(part: &Part, content: &Content) -> bool {
    let textless = content.lines == 0;
    let columns = part.opened.rows.columns();
    let mixed = || columns.holds(PAGES_WITHOUT_TEXT) || columns.holds(PAGES_UNREAD);
    !content.fields.is_empty() && (textless || mixed())
}
