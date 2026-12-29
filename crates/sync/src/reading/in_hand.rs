use std::collections::{BTreeSet, HashMap};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::PageView;
use sift_store::failure::Failure;
use sift_store::holds::{DocumentTaken, DrawnAs, ListedPage, taken_from};
use sift_store::records::PageKey;

use super::document_in_hand::{DocumentInHand, all_to_draw};
use super::hand_over::HandOver;
use super::lacking_readings::LackingReadings;
use super::next_window::NextWindow;
use super::picture_at_model::ModelSide;
use super::wanted::{PictureTurn, WantedPictures, pictures_of};
use crate::done::list_pages;
use crate::drawing_news::{DocumentNews, PageSeen, PageSight, PageWindow};
use crate::hold_queue::ReadAgain;
use crate::holding::drawn_by;
use crate::page_reading::PageReading;
use crate::page_texts::still_drawn;
use crate::run::Run;

const DRAWN_OTHERWISE: &str = "is drawn otherwise each time, so no page can be read from it";
const PAGES_IN_HAND: u64 = 256;

pub(super) struct DocumentsInHand<'a> {
    pub(super) run: &'a Run,
    pub(super) reading: &'a PageReading,
    pub(super) wanted: WantedPictures<'a>,
    pub(super) documents: HashMap<ContentHash, DocumentInHand<'a>>,
    pub(super) lacking: LackingReadings<'a>,
    pub(super) hand_over: HandOver<'a>,
}

struct SeenAgain {
    content: ContentHash,
    awaited: ContentHash,
    sight: PageSight,
}

impl DocumentsInHand<'_> {
    pub(super) fn full(&self) -> bool {
        let mut shorter = self.reading.holds.ranked(self.documents.keys());
        shorter.pop();
        shorter.iter().map(|rank| rank.pages).fold(0, u64::saturating_add) >= PAGES_IN_HAND
    }

    pub(super) fn next_window(&mut self) -> Option<PageWindow> {
        let ranked = self.reading.holds.ranked(self.documents.keys());
        let room_for_pictures = self.reading.room.half_empty();
        NextWindow { documents: &mut self.documents, wanted: &mut self.wanted, ranked, room_for_pictures }.choose()
    }

    pub(super) fn finish(&mut self, picture: &ContentHash) {
        for content in count_read(self, picture) {
            self.hand_on_if_read(content);
        }
    }

    fn hand_on_if_read(&mut self, content: ContentHash) {
        if self.documents.get(&content).is_some_and(DocumentInHand::read) {
            let Some(document) = self.documents.remove(&content) else { return };
            self.hand_over.hand_on(document);
        }
    }

    pub(super) fn open_next(&mut self) -> Result<bool, Failure> {
        let reading = self.reading;
        if self.full() || !reading.holds.any_waits() {
            return Ok(false);
        }
        let Some(taken) = reading.holds.take_next() else { return Ok(false) };
        let (snapshot, io, by) = (self.run.collection.snapshot(), self.run.collection.working(), reading.by());
        let content = taken.content();
        let DocumentTaken { document, pages } = taken_from(io, snapshot.holds(), &content)?;
        let described_otherwise = pages.drawn.is_some_and(|drawn| drawn.by != by);
        let listed = still_drawn(pages, drawn_by(self.run, by));
        let mut own = DocumentInHand::of(taken, document, listed.clone());
        for ListedPage { page, drawn } in listed {
            let Some(drawn) = drawn else { continue };
            if !self.wants(content, &page.view, &drawn)? {
                own.pass_over(&PageKey::of(content, &page.view));
            }
        }
        own.open();
        self.documents.insert(content, if described_otherwise { own.described_otherwise() } else { own });
        tell_pages(self, &content);
        self.hand_on_if_read(content);
        Ok(true)
    }

    fn wants(&mut self, content: ContentHash, view: &PageView, drawn: &DrawnAs) -> Result<bool, Failure> {
        let DrawnAs::Picture { hash } = drawn else { return Ok(false) };
        let lacks = self.lacking.lacks(content, view, *hash)?;
        if lacks {
            self.wanted.want(*hash, PageKey::of(content, view));
        }
        Ok(lacks)
    }

    fn place(&mut self, content: ContentHash, view: &PageView, drawn: &DrawnAs) -> Result<(), Failure> {
        let page = PageKey::of(content, view);
        let Some(document) = self.documents.get_mut(&content) else { return Ok(()) };
        document.draw(&page, drawn.clone());
        if !self.wants(content, view, drawn)?
            && let Some(own) = self.documents.get_mut(&content)
        {
            own.finish(&page);
        }
        Ok(())
    }

    pub(super) fn hear(&mut self, news: DocumentNews, side: &ModelSide<'_>) -> Result<(), Failure> {
        match news {
            DocumentNews::Seen(seen) => self.see(seen, side),
            DocumentNews::OthersLeftOut { content, reason } => {
                let others = self.documents.get_mut(&content).map_or_default(all_to_draw);
                for view in others {
                    self.place(content, &view, &DrawnAs::Nothing { reason: reason.clone() })?;
                }
                tell_pages(self, &content);
                self.hand_on_if_read(content);
                Ok(())
            }
            DocumentNews::Left { content, files } => {
                let Some(document) = self.documents.remove(&content) else { return Ok(()) };
                for picture in pictures_of(&self.wanted, &content) {
                    self.wanted.leave(&picture, &content);
                }
                leave_readings(self, &document);
                if document.taken.put_aside() == ReadAgain::InTheNext {
                    self.reading.leave_files(files);
                }
                Ok(())
            }
        }
    }

    fn see(&mut self, seen: PageSeen, side: &ModelSide<'_>) -> Result<(), Failure> {
        let PageSeen { content, page, sight } = seen;
        if let Some(awaited) = page.hash {
            return self.see_again(SeenAgain { content, awaited, sight }, side);
        }
        match sight {
            PageSight::Shown { hash, picture } => {
                self.place(content, &page.view, &DrawnAs::Picture { hash })?;
                self.wanted.arrive(hash, picture);
            }
            PageSight::Blank(hash) => {
                side.keep_blank(hash)?;
                self.place(content, &page.view, &DrawnAs::Picture { hash })?;
            }
            PageSight::Undrawn(reason) => self.place(content, &page.view, &DrawnAs::Nothing { reason })?,
        }
        tell_pages(self, &content);
        self.hand_on_if_read(content);
        Ok(())
    }

    fn see_again(&mut self, seen: SeenAgain, side: &ModelSide<'_>) -> Result<(), Failure> {
        let SeenAgain { content, awaited, sight } = seen;
        let reason = match sight {
            PageSight::Shown { hash, picture } if hash == awaited => {
                self.wanted.arrive(hash, picture);
                return Ok(());
            }
            PageSight::Blank(hash) if hash == awaited => {
                side.keep_blank(hash)?;
                self.finish(&hash);
                return Ok(());
            }
            PageSight::Shown { picture, .. } => {
                self.reading.room.forgo(picture.as_ref());
                DRAWN_OTHERWISE.to_owned()
            }
            PageSight::Blank(_) => DRAWN_OTHERWISE.to_owned(),
            PageSight::Undrawn(reason) => reason,
        };
        if self.wanted.turn(&awaited) == Some(PictureTurn::AskedFrom(content)) {
            refuse_pages(self, &content, &awaited, &reason);
        }
        Ok(())
    }
}

pub(super) fn count_read(hand: &mut DocumentsInHand<'_>, picture: &ContentHash) -> BTreeSet<ContentHash> {
    hand.run.unpublished_readings.trust_again(picture);
    let shown = hand.wanted.finish(picture);
    for page in &shown {
        hand.documents.entry(page.content).and_modify(|document| document.finish(page));
    }
    shown.iter().map(|page| page.content).collect()
}

fn tell_pages(hand: &mut DocumentsInHand<'_>, content: &ContentHash) {
    let by = drawn_by(hand.run, hand.reading.by());
    if let Some(pages) = hand.documents.get_mut(content).and_then(|document| document.untold(by)) {
        list_pages(&mut locked(&hand.run.done), pages);
    }
}

pub(super) fn only_doubted(hand: &DocumentsInHand<'_>) -> bool {
    hand.wanted.only_doubted() && hand.documents.values().all(DocumentInHand::drawn)
}

fn leave_readings(hand: &DocumentsInHand<'_>, document: &DocumentInHand<'_>) {
    let mut pictures: BTreeSet<ContentHash> = document.pictures().collect();
    let others: BTreeSet<ContentHash> = hand.documents.values().flat_map(DocumentInHand::pictures).collect();
    pictures.retain(|picture| !others.contains(picture));
    hand.run.unpublished_readings.leave(pictures);
}

fn refuse_pages(hand: &mut DocumentsInHand<'_>, content: &ContentHash, awaited: &ContentHash, reason: &str) {
    let pages = hand.wanted.leave(awaited, content);
    let Some(document) = hand.documents.get_mut(content) else { return };
    for page in &pages {
        document.draw(page, DrawnAs::Nothing { reason: reason.to_owned() });
        document.finish(page);
    }
    tell_pages(hand, content);
    hand.hand_on_if_read(*content);
}
