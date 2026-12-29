use sift_core::hash::ContentHash;
use sift_core::time::Deadline;

use crate::container::Imprint;
use crate::failure::Failure;
use crate::files::Draft;
use crate::hold_rows::{DocumentRow, HeldPath, ListedPage, ListedRow, NewHold, PagesDrawn, PathRow};
use crate::indexed::IndexedWriter;
use crate::layer_body::BodyWriter;
use crate::layer_writing::LayerWriting;
use crate::spool::Spool;
use crate::table::TableWriter;

pub struct HoldLayerWriter<'a> {
    body: BodyWriter<'a>,
    paths: IndexedWriter<'a, PathRow>,
    documents: TableWriter<'a, DocumentRow>,
    listed: IndexedWriter<'a, ListedRow>,
    held: u64,
    converted: u64,
}

impl HoldLayerWriter<'_> {
    pub(crate) fn release(&mut self, path: &str) -> Result<(), Failure> {
        self.body.sift(ContentHash::of(path.as_bytes()))?;
        self.paths.add(&PathRow::Released { path: path.to_owned() })
    }

    pub(crate) fn hold_path(&mut self, held: HeldPath) -> Result<(), Failure> {
        self.body.sift(ContentHash::of(held.path.as_bytes()))?;
        self.held = self.held.saturating_add(1);
        self.paths.add(&PathRow::Held(held))
    }

    pub fn hold(&mut self, hold: &NewHold) -> Result<(), Failure> {
        let packed = self.body.append(&hold.converted)?;
        self.converted = self.converted.saturating_add(1);
        self.describe(&DocumentRow::new(hold, packed), hold.pages.listed.iter())
    }

    pub(crate) fn draw(&mut self, drawn: &PagesDrawn) -> Result<(), Failure> {
        self.describe(&DocumentRow::drawn(drawn), drawn.listed.values())
    }

    fn describe<'p>(
        &mut self,
        row: &DocumentRow,
        mut listed: impl Iterator<Item = &'p ListedPage>,
    ) -> Result<(), Failure> {
        let content = row.document.content;
        listed.try_for_each(|page| self.listed.add(&ListedRow::of(content, page)))?;
        self.body.sift(content)?;
        self.documents.add(row)
    }

    #[must_use]
    pub const fn holding(&self) -> u64 {
        self.held.saturating_add(self.converted)
    }
}

impl<'a> LayerWriting<'a, 12> for HoldLayerWriter<'a> {
    const SPOOLS: [&'static str; 12] = [
        "paths",
        "path-blocks",
        "holders",
        "holder-blocks",
        "listed",
        "listed-blocks",
        "pictures",
        "picture-blocks",
        "documents",
        "document-blocks",
        "texts",
        "probes",
    ];

    fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 12], deadline: Deadline) -> Result<Self, Failure> {
        let [paths, path_blocks, holders, holder_blocks, rest @ ..] = spools;
        let [listed, listed_blocks, pictures, picture_blocks, documents, document_blocks, texts, probes] = rest;
        Ok(Self {
            body: BodyWriter::begin(draft, [texts, probes], deadline)?,
            paths: IndexedWriter::new([paths, path_blocks, holders, holder_blocks]),
            documents: TableWriter::new(documents, document_blocks),
            listed: IndexedWriter::new([listed, listed_blocks, pictures, picture_blocks]),
            held: 0,
            converted: 0,
        })
    }

    fn entered(&self) -> u64 {
        self.paths.entered().saturating_add(self.documents.entered())
    }

    fn finish(self) -> Result<Imprint, Failure> {
        let holding = self.holding();
        let Self { mut body, paths, documents, listed, held, .. } = self;
        let released = paths.entered().saturating_sub(held);
        body.count(&[holding, released, documents.entered(), listed.entered()])?;
        body.pour_with_index(paths)?;
        body.pour(documents)?;
        body.pour_with_index(listed)?;
        body.finish()
    }
}
