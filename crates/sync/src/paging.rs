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
use sift_store::records::{PageKey, PageRecord, PagedDocument};
use sift_store::totals::PageTotals;

use crate::changes::Round;
use crate::noting::NotedPages;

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

impl PageBook<'_> {
    pub(crate) fn enter(
        &self,
        fresh: Vec<NotedPages>,
        touched: &BTreeSet<ContentHash>,
        manifest: &mut Manifest,
    ) -> Result<(), Failure> {
        let rows = self.noted(fresh)?;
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
        let rows = advanced(self.before.pages(), self.io, read)?;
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

    fn noted(&self, fresh: Vec<NotedPages>) -> Result<PagedRows, Failure> {
        let (pages, mut rows) = (self.before.pages(), PagedRows::new());
        for noted in fresh {
            let content = noted.document.content;
            let row = noted.document.awaiting(&noted.to_read, &pages.records(self.io, &content)?);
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

fn advanced(pages: &Pages, io: Io<'_>, read: &ReadPages) -> Result<PagedRows, Failure> {
    let mut rows = PagedRows::new();
    let contents: BTreeSet<ContentHash> = read.keys().map(|key| key.content).collect();
    for content in contents {
        let Some(row) = pages.document(io, &content)? else { continue };
        let mut records = pages.records(io, &content)?;
        let first = PageKey { content, page: 0, part: 0 };
        let last = PageKey { content, page: u32::MAX, part: u32::MAX };
        records.extend(read.range(first..=last).map(|(_, page)| page.record.clone()));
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
