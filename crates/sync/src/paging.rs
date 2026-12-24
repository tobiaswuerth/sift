use std::collections::{BTreeMap, BTreeSet, HashSet};

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_index::collection::{Collection, Filing};
use sift_index::snapshot::Snapshot;
use sift_store::catalog::Catalog;
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Layered, Manifest, pages_name};
use sift_store::page_layer::{PAGE_SPOOLS, PageLayerWriter};
use sift_store::pages::Pages;
use sift_store::records::{PageKey, PageOutcome, PageRecord, PagedDocument};
use sift_store::totals::PageTotals;

use crate::changes::Round;
use crate::noting::NotedPages;
use crate::placing::packed;

pub(crate) struct PageBook<'a> {
    pub(crate) collection: &'a Collection,
    pub(crate) io: Io<'a>,
    pub(crate) before: &'a Snapshot,
    pub(crate) after: &'a Catalog,
}

type PagedRows = BTreeMap<ContentHash, PagedDocument>;

pub(crate) struct PageKept {
    pub(crate) record: PageRecord,
    pub(crate) packed: Vec<u8>,
}

pub(crate) type ReadPages = BTreeMap<PageKey, PageKept>;

type FreshPages<'p> = BTreeMap<&'p PageKey, &'p PageKept>;

impl PageBook<'_> {
    pub(crate) fn enter(
        &self,
        fresh: Vec<NotedPages>,
        drawing: u64,
        touched: &BTreeSet<ContentHash>,
        manifest: &mut Manifest,
    ) -> Result<(), Failure> {
        let rows = self.noted(fresh, drawing)?;
        if !rows.is_empty() {
            manifest.pages.extend(self.layered(|writer| rows.values().try_for_each(|row| writer.note(row)))?);
        }
        if manifest.pages.is_empty() {
            return Ok(());
        }
        let noted = rows.keys().filter(|content| !touched.contains(*content));
        for content in touched.iter().chain(noted) {
            manifest.totals = self.moved(manifest.totals, content, rows.get(content))?;
        }
        Ok(())
    }

    pub(crate) fn keep(&self, read: &ReadPages, manifest: &mut Manifest) -> Result<HashSet<ContentHash>, Failure> {
        let (pages, io) = (self.before.pages(), self.io);
        let stays = undrawn(pages, io, read)?;
        let read: FreshPages<'_> = read.iter().chain(&stays).collect();
        let rows = advanced(pages, io, &read)?;
        let kept = read.values().filter(|page| rows.contains_key(&page.record.key.content));
        manifest.pages.extend(self.layered(|writer| {
            rows.values().try_for_each(|row| writer.note(row))?;
            kept.into_iter().try_for_each(|page| writer.keep(page.record.clone(), &page.packed))
        })?);
        for (content, row) in &rows {
            manifest.totals = self.moved(manifest.totals, content, Some(row))?;
        }
        Ok(rows.into_keys().collect())
    }

    fn noted(&self, fresh: Vec<NotedPages>, drawing: u64) -> Result<PagedRows, Failure> {
        let (pages, mut rows) = (self.before.pages(), PagedRows::new());
        for noted in fresh {
            let content = noted.document.content;
            let mut records = pages.records(self.io, &content)?;
            records.retain(|record| record.drawing.version == drawing);
            let row = noted.document.awaiting(&noted.to_read, &records);
            if pages.document(self.io, &content)?.as_ref() != Some(&row) {
                rows.insert(content, row);
            }
        }
        Ok(rows)
    }

    fn moved(
        &self,
        totals: PageTotals,
        content: &ContentHash,
        fresh: Option<&PagedDocument>,
    ) -> Result<PageTotals, Failure> {
        let known = self.before.pages().document(self.io, content)?;
        let Some(now) = fresh.or(known.as_ref()) else { return Ok(totals) };
        let was = known.as_ref().map_or_else(PageTotals::default, PagedDocument::totals);
        let left = totals.minus(was, self.holders(self.before.catalog(), content)?);
        Ok(left.plus(now.totals(), self.holders(self.after, content)?))
    }

    fn holders(&self, catalog: &Catalog, content: &ContentHash) -> Result<u64, Failure> {
        Ok(wide(catalog.holders(self.io, content, usize::MAX)?.len()))
    }

    pub(crate) fn recount(&self, manifest: &mut Manifest) -> Result<(), Failure> {
        let mut totals = PageTotals::default();
        self.open(manifest)?.documents(self.collection.bulk(), &mut |document| {
            totals = totals.plus(document.totals(), self.holders(self.after, &document.content)?);
            Ok(true)
        })?;
        manifest.totals = totals;
        Ok(())
    }

    pub(crate) fn fold(&self, round: Round, manifest: &mut Manifest) -> Result<(), Failure> {
        let mut pages = self.open(manifest)?;
        let mut held = |content: &ContentHash| Ok(round == Round::Midway || self.keeps(content)?);
        while let Some(from) = pages.due() {
            let folded = self.layered(|writer| pages.fold(self.collection.bulk(), from, &mut held, writer))?;
            let merged: Vec<String> = manifest.pages.drain(from..).map(|layer| pages_name(layer.id)).collect();
            manifest.pages.extend(folded);
            pages = self.open(manifest)?;
            self.collection.files().discard(&merged)?;
        }
        Ok(())
    }

    fn keeps(&self, content: &ContentHash) -> Result<bool, Failure> {
        let served = self.before.place(self.io, content)?.is_some();
        Ok(served || !self.after.holders(self.io, content, 1)?.is_empty())
    }

    fn open(&self, manifest: &Manifest) -> Result<Pages, Failure> {
        Pages::open(self.io, self.collection.folder(), &manifest.pages, self.before.pages())
    }

    fn layered(
        &self,
        enter: impl FnOnce(&mut PageLayerWriter<'_>) -> Result<(), Failure>,
    ) -> Result<Option<Layered>, Failure> {
        layer(self.collection, pages_name, |files, name| {
            let spools = files.spools(name, PAGE_SPOOLS);
            let mut writer = PageLayerWriter::begin(files.draft(name)?, spools, self.io.deadline)?;
            enter(&mut writer)?;
            if writer.entered() > 0 { writer.finish().map(Some) } else { Ok(None) }
        })
    }
}

fn undrawn(pages: &Pages, io: Io<'_>, read: &ReadPages) -> Result<ReadPages, Failure> {
    let refused = |page: &&PageKept| matches!(page.record.outcome, PageOutcome::Refused { .. });
    let contents: BTreeSet<ContentHash> = read.values().filter(refused).map(|page| page.record.key.content).collect();
    let (empty, mut stays) = (packed("")?, ReadPages::new());
    for content in contents {
        for record in pages.records(io, &content)? {
            let now = read.get(&record.key).filter(refused).map(|page| page.record.drawing);
            let same = now.filter(|now| now.area == record.drawing.area);
            let (Some(drawing), PageOutcome::Read { .. }) = (same, &record.outcome) else { continue };
            let text = pages.text(io, &record.key, |text| Ok(text.to_vec()))?;
            if let Some(packed) = text.filter(|text| *text != empty) {
                stays.insert(record.key, PageKept { record: PageRecord { drawing, ..record }, packed });
            }
        }
    }
    Ok(stays)
}

fn advanced(pages: &Pages, io: Io<'_>, read: &FreshPages<'_>) -> Result<PagedRows, Failure> {
    let mut rows = PagedRows::new();
    let contents: BTreeSet<ContentHash> = read.keys().map(|key| key.content).collect();
    for content in contents {
        let Some(row) = pages.document(io, &content)? else { continue };
        let first = PageKey { content, page: 0, part: 0 };
        let last = PageKey { content, page: u32::MAX, part: u32::MAX };
        let fresh: Vec<PageRecord> =
            read.range::<PageKey, _>(first..=last).map(|(_, page)| page.record.clone()).collect();
        let mut records = pages.records(io, &content)?;
        records.retain(|record| fresh.first().is_some_and(|now| now.drawing.version == record.drawing.version));
        records.extend(fresh);
        rows.insert(content, row.advanced(&records));
    }
    Ok(rows)
}

pub(crate) fn layer(
    collection: &Collection,
    named: fn(u64) -> String,
    write: impl FnOnce(&Filing<'_>, &str) -> Result<Option<Imprint>, Failure>,
) -> Result<Option<Layered>, Failure> {
    let (id, files) = (collection.fresh(), collection.files());
    let name = named(id);
    let Some(imprint) = write(&files, &name)? else { return files.scrap(&name).map(|()| None) };
    files.promote(&name)?;
    Ok(Some(Layered { id, imprint }))
}
