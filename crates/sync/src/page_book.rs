use std::collections::{BTreeMap, BTreeSet};

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_index::collection::Collection;
use sift_index::entering::{AfterEntry, PagesEntering, ReadingsMade};
use sift_index::snapshot::Snapshot;
use sift_store::catalog::Catalog;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::Manifest;
use sift_store::pages::Pages;
use sift_store::readings::ReadingKey;
use sift_store::records::{PageRecord, PagedDocument};
use sift_store::totals::PageTotals;

use crate::changes::Round;
use crate::noting::NotedPages;

pub(crate) struct PageBook<'a> {
    pub(crate) collection: &'a Collection,
    pub(crate) io: Io<'a>,
    pub(crate) before: &'a Snapshot,
    pub(crate) after: &'a AfterEntry,
}

pub(crate) struct ToEnter<'a> {
    pub(crate) fresh: Vec<NotedPages>,
    pub(crate) touched: &'a BTreeSet<ContentHash>,
    pub(crate) readings: ReadingsMade<'a>,
}

#[derive(Default)]
struct RowsToEnter {
    documents: Vec<PagedDocument>,
    records: Vec<PageRecord>,
}

impl PageBook<'_> {
    pub(crate) fn enter(&self, entering: ToEnter<'_>, manifest: &mut Manifest) -> Result<Vec<ReadingKey>, Failure> {
        let ToEnter { fresh, touched, readings } = entering;
        let RowsToEnter { documents, records } = self.noted(fresh, readings.pictures)?;
        let pages = PagesEntering { documents: &documents, records: &records, readings };
        let kept = self.after.enter_pages(self.collection, &pages, manifest)?;
        if manifest.pages.is_empty() {
            return Ok(kept);
        }
        let rows: BTreeMap<&ContentHash, &PagedDocument> = documents.iter().map(|row| (&row.content, row)).collect();
        let noted = rows.keys().copied().filter(|content| !touched.contains(*content));
        for content in touched.iter().chain(noted) {
            manifest.totals = self.moved(manifest.totals, content, rows.get(content).copied())?;
        }
        Ok(kept)
    }

    fn noted(&self, mut fresh: Vec<NotedPages>, read: &BTreeSet<ContentHash>) -> Result<RowsToEnter, Failure> {
        let (pages, mut rows) = (self.before.pages(), RowsToEnter::default());
        fresh.sort_by_key(|noted| noted.document.content);
        for NotedPages { document, records } in fresh {
            let content = document.content;
            if pages.document(self.io, &content)?.as_ref() != Some(&document) {
                rows.documents.push(document);
            }
            let shows = records.iter().filter_map(PageRecord::picture).any(|picture| read.contains(picture));
            if shows || pages.records(self.io, &content)? != records {
                rows.records.extend(records);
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
        Ok(left.plus(now.totals(), self.holders(self.after.catalog(), content)?))
    }

    fn holders(&self, catalog: &Catalog, content: &ContentHash) -> Result<u64, Failure> {
        Ok(wide(catalog.holders(self.io, content, usize::MAX)?.len()))
    }

    pub(crate) fn recount(&self, manifest: &mut Manifest) -> Result<(), Failure> {
        let mut totals = PageTotals::default();
        let pages = Pages::open(self.io, self.collection.folder(), &manifest.pages, self.before.pages())?;
        pages.documents(self.collection.bulk(), &mut |document| {
            totals = totals.plus(document.totals(), self.holders(self.after.catalog(), &document.content)?);
            Ok(true)
        })?;
        manifest.totals = totals;
        Ok(())
    }

    pub(crate) fn fold(&self, round: Round, manifest: &mut Manifest) -> Result<(), Failure> {
        let carried = &mut |content: &ContentHash| Ok(round == Round::Midway || self.keeps(content)?);
        self.after.fold_pages(self.collection, manifest, carried)
    }

    fn keeps(&self, content: &ContentHash) -> Result<bool, Failure> {
        let served = self.before.place(self.io, content)?.is_some();
        Ok(served || !self.after.catalog().holders(self.io, content, 1)?.is_empty())
    }
}
