use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::wire::{Damaged, Reader};

use crate::container::Container;
use crate::failure::Failure;
use crate::files::Io;
use crate::manifest::{Layered, pages_name};
use crate::page_layer::{PAGE_CONTENTS, PAGE_COUNTS, PAGE_TEXTS, PageLayerWriter};
use crate::records::{KeptPage, PageKey, PageRecord, PagedDocument};
use crate::sieve::{Probe, SieveSection};
use crate::stack::{LayerMark, Sortable, Stacked, Strand, due, merge_newest, stacked};
use crate::table::{RowTable, Rowed};

struct PageLayer {
    id: u64,
    rows: u64,
    container: Container,
    documents: RowTable<PagedDocument>,
    pages: RowTable<KeptPage>,
    contents: SieveSection,
}

struct Layed<'a, R> {
    row: R,
    layer: &'a PageLayer,
}

#[derive(Clone, Default)]
pub struct Pages {
    layers: Vec<Arc<PageLayer>>,
}

impl Stacked for PageLayer {
    fn named(id: u64) -> String {
        pages_name(id)
    }

    fn read_layer(io: Io<'_>, folder: &Path, id: u64) -> Result<Self, Failure> {
        let container = Container::open(io, &folder.join(pages_name(id)))?;
        let counts = container.whole(io, PAGE_COUNTS)?;
        let rows = rows(&counts).map_err(|Damaged| container.damaged())?;
        let (documents, pages) = (RowTable::open(io, &container)?, RowTable::open(io, &container)?);
        let contents = SieveSection::of(&container, PAGE_CONTENTS)?;
        Ok(Self { id, rows, container, documents, pages, contents })
    }

    fn mark(&self) -> LayerMark {
        LayerMark { id: self.id, rows: self.rows, imprint: self.container.imprint() }
    }
}

impl PageLayer {
    const fn documents(&self) -> &RowTable<PagedDocument> {
        &self.documents
    }

    const fn pages(&self) -> &RowTable<KeptPage> {
        &self.pages
    }
}

impl<R: Sortable> Sortable for Layed<'_, R> {
    type Key = R::Key;

    fn key(&self) -> &R::Key {
        self.row.key()
    }
}

fn rows(counts: &[u8]) -> Result<u64, Damaged> {
    let mut reader = Reader::new(counts);
    reader.number()?.checked_add(reader.number()?).ok_or(Damaged)
}

type RowsOf<R> = fn(&PageLayer) -> &RowTable<R>;

fn strand<'a, R: Rowed + 'a>(
    io: Io<'a>,
    layer: &'a PageLayer,
    section: RowsOf<R>,
    from: &'a R::Key,
) -> Strand<'a, Layed<'a, R>> {
    let table = section(layer);
    let mut next = table.before(from);
    Strand::of(move || {
        let Some(rows) = table.block(io, &layer.container, next)? else { return Ok(None) };
        next = next.saturating_add(1);
        Ok(Some(rows.into_iter().filter(|row| row.key() >= from).map(|row| Layed { row, layer }).collect()))
    })
}

fn merge<R: Rowed>(
    io: Io<'_>,
    layers: &[Arc<PageLayer>],
    section: RowsOf<R>,
    from: &R::Key,
    visit: &mut dyn FnMut(Layed<'_, R>) -> Result<bool, Failure>,
) -> Result<(), Failure> {
    let newest_first = layers.iter().rev().map(|layer| strand(io, layer, section, from)).collect();
    merge_newest(newest_first, &mut |row| visit(row))
}

impl Pages {
    pub fn open(io: Io<'_>, folder: &Path, named: &[Layered], known: &Self) -> Result<Self, Failure> {
        Ok(Self { layers: stacked(io, folder, named, &known.layers)? })
    }

    #[must_use]
    pub fn without(&self, lost: u64) -> Self {
        Self { layers: self.layers.iter().filter(|layer| layer.id != lost).cloned().collect() }
    }

    #[must_use]
    pub fn rows(&self) -> Vec<u64> {
        self.layers.iter().map(|layer| layer.rows).collect()
    }

    #[must_use]
    pub fn due(&self) -> Option<usize> {
        due(&self.layers)
    }

    fn holding(&self, io: Io<'_>, content: &ContentHash) -> Result<Vec<Arc<PageLayer>>, Failure> {
        let (probe, mut holding) = (Probe::hashed(content), Vec::new());
        for layer in &self.layers {
            if layer.contents.maybe(io, &layer.container, &probe)? {
                holding.push(Arc::clone(layer));
            }
        }
        Ok(holding)
    }

    pub fn document(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<PagedDocument>, Failure> {
        for layer in self.holding(io, content)?.iter().rev() {
            if let Some(document) = layer.documents.find(io, &layer.container, content)? {
                return Ok(Some(document));
            }
        }
        Ok(None)
    }

    pub fn records(&self, io: Io<'_>, content: &ContentHash) -> Result<Vec<PageRecord>, Failure> {
        let (first, mut records) = (PageKey { content: *content, page: 0, part: 0 }, Vec::new());
        merge(io, &self.holding(io, content)?, PageLayer::pages, &first, &mut |page| {
            let held = page.row.record.key.content == *content;
            records.extend(held.then_some(page.row.record));
            Ok(held)
        })?;
        Ok(records)
    }

    pub fn text(&self, io: Io<'_>, key: &PageKey) -> Result<Option<Vec<u8>>, Failure> {
        for layer in self.holding(io, &key.content)?.iter().rev() {
            if let Some(page) = layer.pages.find(io, &layer.container, key)? {
                return layer.container.read(io, PAGE_TEXTS, page.text).map(Some);
            }
        }
        Ok(None)
    }

    pub fn documents(
        &self,
        io: Io<'_>,
        visit: &mut dyn FnMut(PagedDocument) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        merge(io, &self.layers, PageLayer::documents, &ContentHash::default(), &mut |document| visit(document.row))
    }

    pub fn fold(
        &self,
        io: Io<'_>,
        from: usize,
        held: &mut dyn FnMut(&ContentHash) -> Result<bool, Failure>,
        writer: &mut PageLayerWriter<'_>,
    ) -> Result<(), Failure> {
        let layers = self.layers.get(from..).unwrap_or_default();
        merge(io, layers, PageLayer::documents, &ContentHash::default(), &mut |document| {
            if held(&document.row.content)? {
                writer.note(&document.row)?;
            }
            Ok(true)
        })?;
        let mut last = Upheld::default();
        merge(io, layers, PageLayer::pages, &PageKey::default(), &mut |page| {
            let content = page.row.record.key.content;
            if last.content != Some(content) {
                last = Upheld { content: Some(content), held: held(&content)? };
            }
            if last.held {
                let packed = page.layer.container.read(io, PAGE_TEXTS, page.row.text)?;
                writer.keep(page.row.record, &packed)?;
            }
            Ok(true)
        })
    }
}

#[derive(Default)]
struct Upheld {
    content: Option<ContentHash>,
    held: bool,
}
