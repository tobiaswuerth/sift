use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::wide;

use crate::failure::Failure;
use crate::files::Io;
use crate::hold_rows::{DocumentRow, DrawnBy, HeldPages, HeldPath, ListedPage, ListedRow, PagesDrawn, PathRow};
use crate::indexed::{IndexedTable, any};
use crate::layer_body::{Bodied, LayerBody};
use crate::manifest::held_name;
use crate::records::PageKey;
use crate::sieve::Probe;
use crate::stack::{Sortable, Stacked};
use crate::table::{Layed, RowTable, merge_rows};

pub(crate) struct HoldLayer {
    body: LayerBody,
    paths: IndexedTable<PathRow>,
    documents: RowTable<DocumentRow>,
    listed: IndexedTable<ListedRow>,
}

pub(crate) struct StandingPath {
    pub(crate) place: usize,
    pub(crate) held: HeldPath,
}

struct HoldLink<'a> {
    place: usize,
    layer: &'a Arc<HoldLayer>,
    drawn: Option<DrawnBy>,
}

pub(crate) struct DescribedHold<'a> {
    pub(crate) row: DocumentRow,
    chain: Vec<HoldLink<'a>>,
    converted: ConvertedAt<'a>,
}

struct ConvertedAt<'a> {
    place: usize,
    layer: &'a Arc<HoldLayer>,
    packed: Range<u64>,
}

#[derive(Clone, Default)]
pub(crate) struct HoldStack {
    pub(crate) layers: Vec<Arc<HoldLayer>>,
}

impl Bodied for HoldLayer {
    const COUNTS: usize = 4;

    fn file(id: u64) -> String {
        held_name(id)
    }

    fn within(io: Io<'_>, body: LayerBody) -> Result<Self, Failure> {
        let container = body.container();
        let (paths, listed) = (IndexedTable::open(io, container)?, IndexedTable::open(io, container)?);
        let documents = RowTable::open(io, container)?;
        Ok(Self { body, paths, documents, listed })
    }

    fn body(&self) -> &LayerBody {
        &self.body
    }
}

impl HoldLayer {
    pub(crate) const fn holding(&self) -> u64 {
        let [holding, ..] = self.body.counts();
        holding
    }

    const fn paths(&self) -> &RowTable<PathRow> {
        self.paths.rows()
    }

    const fn documents(&self) -> &RowTable<DocumentRow> {
        &self.documents
    }

    const fn listed(&self) -> &RowTable<ListedRow> {
        self.listed.rows()
    }
}

impl DescribedHold<'_> {
    pub(crate) fn pages(&self, io: Io<'_>) -> Result<HeldPages, Failure> {
        let listed: Vec<ListedPage> = self.listed_from(io, 0)?.into_values().collect();
        if wide(listed.len()) == self.row.pages {
            return Ok(HeldPages { drawn: self.row.drawn, listed });
        }
        Err(self.chain.first().map_or_else(|| self.damaged(), |newest| newest.layer.container().damaged()))
    }

    fn listed_from(&self, io: Io<'_>, from: usize) -> Result<BTreeMap<PageKey, ListedPage>, Failure> {
        let (content, mut listed) = (self.row.document.content, BTreeMap::new());
        let earlier = |key: &PageKey| key.content < content;
        let links = self.chain.iter().rev().filter(|link| link.place >= from);
        let layers: Vec<Arc<HoldLayer>> = links.map(|link| Arc::clone(link.layer)).collect();
        merge_rows(io, &layers, HoldLayer::listed, &earlier, &mut |found| {
            let ListedRow { key, listed: ListedPage { page, drawn } } = found.row;
            let same = key.content == content;
            let drawn = drawn.filter(|_| self.drawn_like_now(found.layer));
            listed.extend(same.then_some((key, ListedPage { page, drawn })));
            Ok(same)
        })?;
        Ok(listed)
    }

    fn drawn_like_now(&self, layer: &Arc<HoldLayer>) -> bool {
        let link = self.chain.iter().find(|link| Arc::ptr_eq(link.layer, layer));
        let drawn = link.and_then(|link| link.drawn).zip(self.row.drawn);
        drawn.is_some_and(|(drawn, now)| drawn.draws_like(&now))
    }

    pub(crate) fn drawn_from(&self, io: Io<'_>, from: usize) -> Result<PagesDrawn, Failure> {
        let drawn = self.row.drawn.ok_or_else(|| self.damaged())?;
        let mut listed = self.listed_from(io, from)?;
        listed.retain(|_, page| page.drawn.is_some());
        let (document, pages, all) = (self.row.document.clone(), self.row.pages, self.row.all_drawn);
        Ok(PagesDrawn { document, drawn, pages, all, listed })
    }

    fn shows(&self, io: Io<'_>, layer: &Arc<HoldLayer>, key: &PageKey) -> Result<bool, Failure> {
        let newer = || self.chain.iter().take_while(|link| !Arc::ptr_eq(link.layer, layer));
        let chained = newer().count() < self.chain.len();
        let listed = |link: &HoldLink<'_>| link.layer.listed().find(io, link.layer.container(), key);
        Ok(chained && self.drawn_like_now(layer) && !any(newer(), |link| Ok(listed(link)?.is_some()))?)
    }

    pub(crate) const fn converted_place(&self) -> usize {
        self.converted.place
    }

    pub(crate) fn converted(&self, io: Io<'_>) -> Result<Vec<u8>, Failure> {
        self.converted.layer.body.text(io, self.converted.packed.clone())
    }

    pub(crate) fn damaged(&self) -> Failure {
        self.converted.layer.container().damaged()
    }
}

impl HoldStack {
    pub(crate) fn described(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<DescribedHold<'_>>, Failure> {
        let (probe, mut newest, mut chain) = (Probe::hashed(content), None, Vec::new());
        for (place, layer) in self.layers.iter().enumerate().rev() {
            let near = layer.body.maybe(io, &probe)?;
            let Some(row) = (if near { layer.documents.find(io, layer.container(), content)? } else { None }) else {
                continue;
            };
            chain.push(HoldLink { place, layer, drawn: row.drawn });
            let packed = row.packed.clone();
            let row = newest.unwrap_or(row);
            if let Some(packed) = packed {
                let converted = ConvertedAt { place, layer, packed };
                return Ok(Some(DescribedHold { row, chain, converted }));
            }
            newest = Some(row);
        }
        Ok(None)
    }

    pub(crate) fn standing(&self, io: Io<'_>, path: &str) -> Result<Option<StandingPath>, Failure> {
        let (probe, key) = (Probe::of(path), path.to_owned());
        for (place, layer) in self.layers.iter().enumerate().rev() {
            let near = layer.body.maybe(io, &probe)?;
            let row = if near { layer.paths.rows().find(io, layer.container(), &key)? } else { None };
            match row {
                Some(PathRow::Held(held)) => {
                    let whole = self.described(io, &held.content)?.is_some();
                    return Ok(whole.then_some(StandingPath { place, held }));
                }
                Some(PathRow::Released { .. }) => return Ok(None),
                None => {}
            }
        }
        Ok(None)
    }

    pub(crate) fn any_holder(
        &self,
        io: Io<'_>,
        content: &ContentHash,
        wanted: &mut dyn FnMut(&HeldPath) -> bool,
    ) -> Result<bool, Failure> {
        any(&self.layers, |layer| {
            layer.paths.any(io, layer.container(), content, &mut |row| {
                let standing = self.standing(io, row.key())?.filter(|standing| standing.held.content == *content);
                Ok(standing.is_some_and(|standing| wanted(&standing.held)))
            })
        })
    }

    pub(crate) fn holds(&self, io: Io<'_>, content: &ContentHash) -> Result<bool, Failure> {
        self.any_holder(io, content, &mut |_| true)
    }

    pub(crate) fn walk(
        &self,
        io: Io<'_>,
        from: usize,
        visit: &mut dyn FnMut(PathRow) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        let layers = self.layers.get(from..).unwrap_or_default();
        merge_rows(io, layers, HoldLayer::paths, &|_| false, &mut |found| visit(found.row))
    }

    pub(crate) fn walk_from(
        &self,
        io: Io<'_>,
        first: &str,
        visit: &mut dyn FnMut(PathRow) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        let earlier = |path: &String| path.as_str() < first;
        merge_rows(io, &self.layers, HoldLayer::paths, &earlier, &mut |found| visit(found.row))
    }

    pub(crate) fn describe(
        &self,
        io: Io<'_>,
        from: usize,
        visit: &mut dyn FnMut(DescribedHold<'_>) -> Result<bool, Failure>,
    ) -> Result<(), Failure> {
        let layers = self.layers.get(from..).unwrap_or_default();
        merge_rows(io, layers, HoldLayer::documents, &|_| false, &mut |Layed { row, .. }| {
            let content = row.document.content;
            let found = if self.holds(io, &content)? { self.described(io, &content)? } else { None };
            found.map_or(Ok(true), &mut *visit)
        })
    }

    pub(crate) fn any_to_draw(&self, io: Io<'_>) -> Result<bool, Failure> {
        let mut found = false;
        self.describe(io, 0, &mut |held| {
            found = !held.row.all_drawn;
            Ok(!found)
        })?;
        Ok(found)
    }

    fn shows(&self, io: Io<'_>, layer: &Arc<HoldLayer>, key: &PageKey) -> Result<bool, Failure> {
        let own = layer.documents.find(io, layer.container(), &key.content)?;
        own.ok_or_else(|| layer.container().damaged())?;
        self.described(io, &key.content)?.map_or(Ok(false), |found| found.shows(io, layer, key))
    }

    pub(crate) fn lists(&self, io: Io<'_>, picture: &ContentHash) -> Result<bool, Failure> {
        any(&self.layers, |layer| {
            layer.listed.any(io, layer.container(), picture, &mut |row| {
                Ok(self.shows(io, layer, &row.key)? && self.holds(io, &row.key.content)?)
            })
        })
    }
}
