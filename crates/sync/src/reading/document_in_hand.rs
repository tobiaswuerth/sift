use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::PageView;
use sift_store::holds::{DrawnAs, DrawnBy, HeldDocument, ListedPage, PagesDrawn};
use sift_store::records::PageKey;

use crate::drawing_news::AwaitedPage;
use crate::hold_queue::TakenHold;

const MOST_WINDOW: usize = 8;

struct PageInHand {
    listed: ListedPage,
    finished: bool,
}

pub(super) struct WholeInHand<'a> {
    pub(super) taken: TakenHold<'a>,
    pub(super) listed: Vec<ListedPage>,
}

pub(super) struct DocumentInHand<'a> {
    pub(super) taken: TakenHold<'a>,
    held: HeldDocument,
    pub(super) stops: Arc<AtomicU32>,
    untold: BTreeMap<PageKey, ListedPage>,
    described_by_this_reading: bool,
    pages: BTreeMap<PageKey, PageInHand>,
    to_draw: VecDeque<PageView>,
    undrawn: usize,
    unfinished: usize,
}

impl<'a> From<DocumentInHand<'a>> for WholeInHand<'a> {
    fn from(document: DocumentInHand<'a>) -> Self {
        let DocumentInHand { taken, pages, .. } = document;
        Self { taken, listed: pages.into_values().map(|own| own.listed).collect() }
    }
}

impl<'a> DocumentInHand<'a> {
    pub(super) fn of(taken: TakenHold<'a>, held: HeldDocument, pages: Vec<ListedPage>) -> Self {
        let content = held.content;
        let awaited = || pages.iter().filter(|listed| listed.drawn.is_none()).map(|listed| listed.page.view);
        let (whole, figures): (Vec<PageView>, Vec<PageView>) = awaited().partition(|view| view.part == 0);
        let to_draw: VecDeque<PageView> = whole.into_iter().chain(figures).collect();
        let own =
            |listed: ListedPage| (PageKey::of(content, &listed.page.view), PageInHand { listed, finished: false });
        let undrawn = to_draw.len();
        let pages: BTreeMap<PageKey, PageInHand> = pages.into_iter().map(own).collect();
        let (stops, untold, unfinished) = (Arc::default(), BTreeMap::new(), pages.len());
        Self { taken, held, stops, untold, described_by_this_reading: true, pages, to_draw, undrawn, unfinished }
    }

    pub(super) fn described_otherwise(self) -> Self {
        Self { described_by_this_reading: false, ..self }
    }

    pub(super) const fn drawn(&self) -> bool {
        self.undrawn == 0
    }

    pub(super) fn draw(&mut self, page: &PageKey, drawn: DrawnAs) {
        let Some(own) = self.pages.get_mut(page) else { return };
        self.undrawn = self.undrawn.saturating_sub(usize::from(own.listed.drawn.is_none()));
        own.listed.drawn = Some(drawn);
        self.untold.insert(*page, own.listed.clone());
    }

    pub(super) fn untold(&mut self, drawn: DrawnBy) -> Option<PagesDrawn> {
        if self.untold.is_empty() && self.described_by_this_reading {
            return None;
        }
        self.described_by_this_reading = true;
        let listed = std::mem::take(&mut self.untold);
        let (document, pages, all) = (self.held.clone(), wide(self.pages.len()), self.drawn());
        Some(PagesDrawn { document, drawn, pages, all, listed })
    }

    pub(super) fn pass_over(&mut self, page: &PageKey) -> bool {
        let first = self.pages.get_mut(page).is_some_and(|own| !std::mem::replace(&mut own.finished, true));
        self.unfinished = self.unfinished.saturating_sub(usize::from(first));
        first
    }

    pub(super) fn open(&self) {
        self.taken.open(wide(self.unfinished));
    }

    pub(super) fn finish(&mut self, page: &PageKey) {
        if self.pass_over(page) {
            self.taken.finish_page();
        }
    }

    pub(super) const fn read(&self) -> bool {
        self.unfinished == 0 && self.drawn()
    }

    pub(super) fn pictures(&self) -> impl Iterator<Item = ContentHash> + '_ {
        self.pages.values().filter_map(|own| own.listed.picture().copied())
    }
}

pub(super) fn first_drawing(document: &mut DocumentInHand<'_>) -> VecDeque<AwaitedPage> {
    let left = &mut document.to_draw;
    let figures = left.front().is_some_and(|view| view.part > 0);
    let alike = left.iter().take(MOST_WINDOW).take_while(|view| (view.part > 0) == figures).count();
    left.drain(..alike).map(|view| AwaitedPage { view, hash: None }).collect()
}

pub(super) fn all_to_draw(document: &mut DocumentInHand<'_>) -> VecDeque<PageView> {
    std::mem::take(&mut document.to_draw)
}

pub(super) fn redrawing(document: &DocumentInHand<'_>, away: impl Fn(&ContentHash) -> bool) -> VecDeque<AwaitedPage> {
    let left = || document.pages.values().filter(|own| !own.finished);
    let whole = left().filter(|own| own.listed.page.view.part == 0);
    let figures = left().filter(|own| own.listed.page.view.part > 0);
    let mut met = BTreeSet::new();
    let once = whole.chain(figures).filter_map(|own| {
        let hash = own.listed.picture().copied().filter(|picture| away(picture) && met.insert(*picture))?;
        Some(AwaitedPage { view: own.listed.page.view, hash: Some(hash) })
    });
    once.take(MOST_WINDOW).collect()
}
