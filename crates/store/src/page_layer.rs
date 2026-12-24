use sift_core::hash::ContentHash;
use sift_core::time::Deadline;
use sift_core::wire::Writer;

use crate::container::{Imprint, Packer};
use crate::failure::Failure;
use crate::files::Draft;
use crate::hashed::{HashSections, Holding};
use crate::layer::HELD_AT_ONCE;
use crate::records::{KeptPage, PageOutcome, PageRecord, PagedDocument};
use crate::section::Grain;
use crate::sieving::Sieving;
use crate::sorting::Sorting;
use crate::spool::Spool;
use crate::table::TableWriter;

pub const PAGE_SPOOLS: [&str; 8] =
    ["documents", "document-blocks", "pages", "page-blocks", "texts", "probes", "pictures", "picture-blocks"];
pub(crate) const PAGE_COUNTS: &str = "counts";
pub(crate) const PAGE_TEXTS: &str = "texts";
pub(crate) const PAGE_CONTENTS: &str = "contents";
pub(crate) const PICTURES: HashSections = HashSections { held: "pictures", heads: "picture-blocks" };

pub struct PageLayerWriter<'a> {
    packer: Packer,
    documents: TableWriter<'a>,
    pages: TableWriter<'a>,
    texts: Spool<'a>,
    contents: Sieving<'a>,
    pictures: Sorting<'a>,
    picture_blocks: Spool<'a>,
    last: Option<ContentHash>,
    deadline: Deadline,
}

impl<'a> PageLayerWriter<'a> {
    pub fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 8], deadline: Deadline) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, PAGE_COUNTS)?;
        let [documents, document_blocks, pages, page_blocks, texts, probes, pictures, picture_blocks] = spools;
        Ok(Self {
            packer,
            documents: TableWriter::new(documents, document_blocks),
            pages: TableWriter::new(pages, page_blocks),
            texts,
            contents: Sieving::new(probes),
            pictures: Sorting::new(pictures, HELD_AT_ONCE),
            picture_blocks,
            last: None,
            deadline,
        })
    }

    #[must_use]
    pub const fn entered(&self) -> u64 {
        self.documents.entered().saturating_add(self.pages.entered())
    }

    pub fn note(&mut self, document: &PagedDocument) -> Result<(), Failure> {
        self.contents.add(&document.content)?;
        self.documents.add(document)
    }

    pub fn keep(&mut self, record: PageRecord, packed: &[u8]) -> Result<(), Failure> {
        let content = record.key.content;
        if self.last != Some(content) {
            self.contents.add(&content)?;
            self.last = Some(content);
        }
        if let PageOutcome::Read { picture, .. } = &record.outcome {
            self.pictures.add(Holding { content: *picture, ordinal: self.pages.block() })?;
        }
        let start = self.texts.written();
        self.texts.append(packed)?;
        self.pages.add(&KeptPage { record, text: start..self.texts.written() })
    }

    pub fn finish(mut self) -> Result<Imprint, Failure> {
        let (packer, deadline) = (&mut self.packer, self.deadline);
        let mut counts = Writer::default();
        counts.number(self.documents.entered());
        counts.number(self.pages.entered());
        packer.write(&counts.finish())?;
        self.documents.pour::<PagedDocument>(packer, deadline)?;
        self.pages.pour::<KeptPage>(packer, deadline)?;
        packer.section_in(PAGE_TEXTS, Grain::Scattered)?;
        self.texts.pour(packer, deadline)?;
        packer.section(PAGE_CONTENTS)?;
        packer.write(&self.contents.sieve(HELD_AT_ONCE, deadline)?)?;
        self.pictures.index(packer, self.picture_blocks, &PICTURES, deadline)?;
        self.packer.finish()
    }
}
