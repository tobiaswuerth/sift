use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;

use crate::failure::Failure;
use crate::files::Io;
use crate::holds::Holds;
use crate::indexed::{IndexedTable, any};
use crate::layer_body::{Bodied, LayerBody};
use crate::manifest::{Layered, pages_name};
use crate::page_layer::PageLayerWriter;
use crate::readings::{PictureAsked, PictureReading, ReadingKey, ReadingRow, StepRead};
use crate::records::{PageKey, PageRecord, PagedDocument};
use crate::sieve::Probe;
use crate::stack::{Stacked, due, stacked};
use crate::table::{Layed, RowTable, merge_rows};

struct PageLayer {
    body: LayerBody,
    documents: RowTable<PagedDocument>,
    pages: IndexedTable<PageRecord>,
    readings: RowTable<ReadingRow>,
}

pub struct PageNeeds<'a> {
    pub carried: &'a mut dyn FnMut(&ContentHash) -> Result<bool, Failure>,
    pub holds: &'a Holds,
}

#[derive(Clone, Default)]
pub struct Pages {
    layers: Vec<Arc<PageLayer>>,
}

impl Bodied for PageLayer {
    const COUNTS: usize = 3;

    fn file(id: u64) -> String {
        pages_name(id)
    }

    fn within(io: Io<'_>, body: LayerBody) -> Result<Self, Failure> {
        let (documents, readings) = (RowTable::open(io, body.container())?, RowTable::open(io, body.container())?);
        let pages = IndexedTable::open(io, body.container())?;
        Ok(Self { body, documents, pages, readings })
    }

    fn body(&self) -> &LayerBody {
        &self.body
    }
}

impl PageLayer {
    const fn documents(&self) -> &RowTable<PagedDocument> {
        &self.documents
    }

    const fn pages(&self) -> &RowTable<PageRecord> {
        self.pages.rows()
    }

    const fn readings(&self) -> &RowTable<ReadingRow> {
        &self.readings
    }
}

impl Pages {
    pub fn open(io: Io<'_>, folder: &Path, named: &[Layered], known: &Self) -> Result<Self, Failure> {
        Ok(Self { layers: stacked(io, folder, named, &known.layers)? })
    }

    #[must_use]
    pub fn without(&self, lost: u64) -> Self {
        Self { layers: self.layers.iter().filter(|layer| layer.mark().id != lost).cloned().collect() }
    }

    #[must_use]
    pub fn rows(&self) -> Vec<u64> {
        self.layers.iter().map(|layer| layer.mark().rows).collect()
    }

    #[must_use]
    pub fn due(&self) -> Option<usize> {
        due(&self.layers)
    }

    fn holding(&self, io: Io<'_>, content: &ContentHash) -> Result<Vec<Arc<PageLayer>>, Failure> {
        let (probe, mut holding) = (Probe::hashed(content), Vec::new());
        for layer in &self.layers {
            if layer.body.maybe(io, &probe)? {
                holding.push(Arc::clone(layer));
            }
        }
        Ok(holding)
    }

    pub fn document(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<PagedDocument>, Failure> {
        for layer in self.holding(io, content)?.iter().rev() {
            if let Some(document) = layer.documents.find(io, layer.container(), content)? {
                return Ok(Some(document));
            }
        }
        Ok(None)
    }

    pub fn records(&self, io: Io<'_>, content: &ContentHash) -> Result<Vec<PageRecord>, Failure> {
        let (earlier, mut records) = (|key: &PageKey| key.content < *content, Vec::new());
        merge_rows(io, &self.holding(io, content)?, PageLayer::pages, &earlier, &mut |page| {
            let same = page.row.key.content == *content;
            records.extend(same.then_some(page.row));
            Ok(same)
        })?;
        Ok(records)
    }

    pub fn documents(
        &self,
        io: Io<'_>,
        visit: &mut dyn FnMut(PagedDocument) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        merge_rows(io, &self.layers, PageLayer::documents, &|_| false, &mut |document| visit(document.row))
    }

    pub fn fold(
        &self,
        io: Io<'_>,
        from: usize,
        needs: &mut PageNeeds<'_>,
        writer: &mut PageLayerWriter<'_>,
    ) -> Result<(), Failure> {
        let layers = self.layers.get(from..).unwrap_or_default();
        merge_rows(io, layers, PageLayer::documents, &|_| false, &mut |document| {
            if (needs.carried)(&document.row.content)? {
                writer.note(&document.row)?;
            }
            Ok(true)
        })?;
        let mut last = LastAsked::default();
        merge_rows(io, layers, PageLayer::pages, &|_| false, &mut |page| {
            if last.answer(&page.row.key.content, &mut *needs.carried)? {
                writer.keep(&page.row)?;
            }
            Ok(true)
        })?;
        fold_readings(self, io, from, needs, writer)
    }
}

fn fold_readings(
    pages: &Pages,
    io: Io<'_>,
    from: usize,
    needs: &mut PageNeeds<'_>,
    writer: &mut PageLayerWriter<'_>,
) -> Result<(), Failure> {
    let (layers, mut last) = (pages.layers.get(from..).unwrap_or_default(), LastAsked::default());
    let unknown = needs.holds.stack.any_to_draw(io)?;
    merge_rows(io, layers, PageLayer::readings, &|_| false, &mut |Layed { row, layer }| {
        let needed = &mut |picture: &ContentHash| {
            Ok(unknown || needs.holds.stack.lists(io, picture)? || shown(pages, io, picture, &mut *needs.carried)?)
        };
        if last.answer(&row.key.asked.picture, needed)? {
            writer.keep_reading(&reading(io, layer, row)?)?;
        }
        Ok(true)
    })
}

fn reading(io: Io<'_>, layer: &PageLayer, row: ReadingRow) -> Result<PictureReading, Failure> {
    let ReadingRow { key, outcome, packed } = row;
    Ok(PictureReading { key, outcome, packed: layer.body.text(io, packed)? })
}

type HashAsked<'a> = dyn FnMut(&ContentHash) -> Result<bool, Failure> + 'a;

#[derive(Default)]
struct LastAsked {
    hash: Option<ContentHash>,
    answer: bool,
}

impl LastAsked {
    fn answer(&mut self, hash: &ContentHash, ask: &mut HashAsked<'_>) -> Result<bool, Failure> {
        if self.hash != Some(*hash) {
            *self = Self { hash: Some(*hash), answer: ask(hash)? };
        }
        Ok(self.answer)
    }
}

fn shown(pages: &Pages, io: Io<'_>, picture: &ContentHash, carried: &mut HashAsked<'_>) -> Result<bool, Failure> {
    any(&pages.layers, |layer| layer.pages.any(io, layer.container(), picture, &mut |page| carried(&page.key.content)))
}

fn walk_steps(
    pages: &Pages,
    io: Io<'_>,
    asked: &PictureAsked,
    take: &mut dyn FnMut(&PageLayer, ReadingRow) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let earlier = |key: &ReadingKey| key.asked < *asked;
    merge_rows(io, &pages.holding(io, &asked.picture)?, PageLayer::readings, &earlier, &mut |Layed { row, layer }| {
        let same = row.key.asked == *asked;
        if same {
            take(layer, row)?;
        }
        Ok(same)
    })
}

pub fn readings_of(pages: &Pages, io: Io<'_>, asked: &PictureAsked) -> Result<Vec<PictureReading>, Failure> {
    let mut found = Vec::new();
    walk_steps(pages, io, asked, &mut |layer, row| {
        found.push(reading(io, layer, row)?);
        Ok(())
    })?;
    Ok(found)
}

pub fn steps_of(pages: &Pages, io: Io<'_>, asked: &PictureAsked) -> Result<Vec<StepRead>, Failure> {
    let mut found = Vec::new();
    walk_steps(pages, io, asked, &mut |_, row| {
        found.push(StepRead { step: row.key.step, outcome: row.outcome });
        Ok(())
    })?;
    Ok(found)
}
