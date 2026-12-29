use sift_core::time::Deadline;

use crate::container::Imprint;
use crate::failure::Failure;
use crate::files::Draft;
use crate::indexed::IndexedWriter;
use crate::layer_body::BodyWriter;
use crate::layer_writing::LayerWriting;
use crate::readings::{PictureReading, ReadingRow};
use crate::records::{PageRecord, PagedDocument};
use crate::spool::Spool;
use crate::table::TableWriter;

pub struct PageLayerWriter<'a> {
    body: BodyWriter<'a>,
    documents: TableWriter<'a, PagedDocument>,
    pages: IndexedWriter<'a, PageRecord>,
    readings: TableWriter<'a, ReadingRow>,
}

impl PageLayerWriter<'_> {
    pub fn note(&mut self, document: &PagedDocument) -> Result<(), Failure> {
        self.body.sift(document.content)?;
        self.documents.add(document)
    }

    pub fn keep(&mut self, record: &PageRecord) -> Result<(), Failure> {
        self.body.sift(record.key.content)?;
        self.pages.add(record)
    }

    pub fn keep_reading(&mut self, reading: &PictureReading) -> Result<(), Failure> {
        let PictureReading { key, outcome, packed } = reading;
        self.body.sift(key.asked.picture)?;
        let packed = self.body.append(packed)?;
        self.readings.add(&ReadingRow { key: *key, outcome: outcome.clone(), packed })
    }
}

impl<'a> LayerWriting<'a, 10> for PageLayerWriter<'a> {
    const SPOOLS: [&'static str; 10] = [
        "documents",
        "document-blocks",
        "readings",
        "reading-blocks",
        "pages",
        "page-blocks",
        "pictures",
        "picture-blocks",
        "texts",
        "probes",
    ];

    fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 10], deadline: Deadline) -> Result<Self, Failure> {
        let [documents, document_blocks, readings, reading_blocks, rest @ ..] = spools;
        let [pages, page_blocks, pictures, picture_blocks, texts, probes] = rest;
        Ok(Self {
            body: BodyWriter::begin(draft, [texts, probes], deadline)?,
            documents: TableWriter::new(documents, document_blocks),
            pages: IndexedWriter::new([pages, page_blocks, pictures, picture_blocks]),
            readings: TableWriter::new(readings, reading_blocks),
        })
    }

    fn entered(&self) -> u64 {
        self.documents.entered().saturating_add(self.pages.entered()).saturating_add(self.readings.entered())
    }

    fn finish(self) -> Result<Imprint, Failure> {
        let Self { mut body, documents, pages, readings } = self;
        body.count(&[documents.entered(), pages.entered(), readings.entered()])?;
        body.pour(documents)?;
        body.pour_with_index(pages)?;
        body.pour(readings)?;
        body.finish()
    }
}
