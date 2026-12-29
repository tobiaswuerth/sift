use sift_core::hash::ContentHash;
use sift_core::page::PageView;
use sift_store::failure::Failure;
use sift_store::records::ReadBy;

use crate::holding::readings_known;
use crate::page_texts::ReadingsKnown;
use crate::run::Run;

pub(super) struct LackingReadings<'a> {
    run: &'a Run,
    by: ReadBy,
    known: Option<ReadingsKnown<'a>>,
}

impl<'a> LackingReadings<'a> {
    pub(super) const fn of(run: &'a Run, by: ReadBy) -> Self {
        Self { run, by, known: None }
    }

    pub(super) fn lacks(
        &mut self,
        content: ContentHash,
        view: &PageView,
        picture: ContentHash,
    ) -> Result<bool, Failure> {
        let known = self.known.take().filter(|known| known.content == content);
        let known = known.map_or_else(|| readings_known(self.run, content), Ok)?;
        let lacks = known.lacks(view, picture, self.by);
        self.known = Some(known);
        lacks
    }
}
