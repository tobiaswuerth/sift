use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use sift_convert::{ConvertFault, FILE_CHANGED};
use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::at;
use sift_core::page::PageView;
use sift_core::wire::Damaged;
use sift_proto::converting::Sent;
use sift_proto::page::{DrawnPage, PIXEL_BYTES, PagesWanted, Picture};
use sift_store::holds::holders;

use super::drawer_at_hand::{DrawerAtHand, DrawingHalt, undrawn};
use crate::converting::{MOST_FILE, rewritten};
use crate::drawing_news::{AwaitedPage, DocumentNews, DrawnNews, PageSeen, PageSight, PageWindow};
use crate::page_reading::PageReading;
use crate::reader_mailbox::ReaderMailbox;
use crate::report::Skipped;
use crate::run::{Run, checked};
use crate::work::PageHolder;

const MOST_STOPS: u32 = 8;
const MISSHAPEN: &str = "was drawn as something that is no picture";
const LIKE_OTHERS: &str = "is left out, as 8 pages of its file before it stopped the convert worker";

pub(super) struct Drawing<'a> {
    pub(super) run: &'a Run,
    pub(super) reading: &'a PageReading,
}

struct DrawingSheet {
    content: ContentHash,
    stops: Arc<AtomicU32>,
    pages: VecDeque<AwaitedPage>,
    doubted: Option<PageView>,
}

enum Drew {
    Pages,
    Changed(ConvertFault),
    Ended(ConvertFault),
}

impl Drawing<'_> {
    pub(super) fn draw(&self) -> Result<(), DrawingHalt> {
        let mut drawer = DrawerAtHand { open: self.reading.plan.drawers.open.as_ref(), held: None };
        while let Some(window) = self.reading.desk.window() {
            self.window(&mut drawer, window)?;
        }
        Ok(())
    }

    fn holders(&self, content: &ContentHash) -> Vec<PageHolder> {
        let (snapshot, paths) = (self.run.collection.snapshot(), &self.run.held_paths);
        let held = holders(self.run.collection.working(), snapshot.holds(), content);
        let held = checked(self.run, held, Vec::new()).into_iter();
        held.filter(|held| paths.is_held(&held.path)).filter_map(|held| paths.holder(held)).collect()
    }

    fn window(&self, at_hand: &mut DrawerAtHand<'_>, window: PageWindow) -> Result<(), DrawingHalt> {
        let PageWindow { content, stops, pages } = window;
        let mut sheet = DrawingSheet { content, stops, pages, doubted: None };
        let mut files = Vec::new();
        for holder in self.holders(&content) {
            let Some(reason) = self.unreadable(at_hand, &holder, &mut sheet)? else { return Ok(()) };
            files.push(Skipped { path: holder.address(), reason });
        }
        self.reading.mailbox.tell(DrawnNews::OfDocument(DocumentNews::Left { content, files }));
        Ok(())
    }

    fn unreadable(
        &self,
        at_hand: &mut DrawerAtHand<'_>,
        holder: &PageHolder,
        sheet: &mut DrawingSheet,
    ) -> Result<Option<String>, DrawingHalt> {
        while !sheet.pages.is_empty() && !self.reading.mailbox.closed() {
            let sent = match self.sent(holder) {
                Ok(sent) => sent,
                Err(fault) => return Ok(Some(fault.to_string())),
            };
            match self.asked(at_hand, holder, &sent, sheet)? {
                Drew::Pages => return Ok(None),
                Drew::Changed(fault) => return Ok(Some(fault.to_string())),
                Drew::Ended(ConvertFault::Refused(reason)) => {
                    let all = std::mem::take(&mut sheet.pages);
                    refuse(&self.reading.mailbox, sheet, all, &reason);
                }
                Drew::Ended(fault) => self.doubt(at_hand, holder, sheet, &fault)?,
            }
        }
        Ok(None)
    }

    fn sent(&self, holder: &PageHolder) -> Result<Sent, ConvertFault> {
        let PageHolder { path, stamp, .. } = holder;
        let changed = || ConvertFault::Changed(FILE_CHANGED.to_owned());
        if stamp.size > MOST_FILE {
            rewritten(self.run.source.as_ref(), path, *stamp).map_or(Ok(()), Err)?;
            let local = self.run.source.local(path).ok_or_else(changed)?;
            return Ok(Sent::Path { path: local.to_string_lossy().into_owned(), size: stamp.size });
        }
        let read = self.run.source.read(path, 0, MOST_FILE);
        let read = read.map_err(|failure| ConvertFault::Changed(failure.to_string()))?;
        if read.stamp == *stamp { Ok(Sent::Bytes(read.bytes)) } else { Err(changed()) }
    }

    fn asked(
        &self,
        at_hand: &mut DrawerAtHand<'_>,
        holder: &PageHolder,
        sent: &Sent,
        sheet: &mut DrawingSheet,
    ) -> Result<Drew, DrawingHalt> {
        let drawer = at_hand.take()?;
        let within = holder.within.clone();
        let (longest, mailbox) = (self.reading.plan.longest, &self.reading.mailbox);
        let wanted = PagesWanted { within, pages: sheet.pages.iter().map(|page| page.view).collect(), longest };
        let (mut changed, mut unchecked) = (None, matches!(sent, Sent::Path { .. }));
        let ended = drawer.draw(&holder.path, sent, &wanted, &mut |view, page| {
            if std::mem::take(&mut unchecked) {
                changed = rewritten(self.run.source.as_ref(), &holder.path, holder.stamp);
            }
            if changed.is_some() {
                return ControlFlow::Break(());
            }
            let awaited = sheet.pages.pop_front().and_then(|left| left.hash);
            put(mailbox, sheet.content, AwaitedPage { view: *view, hash: awaited }, self.sighted(page));
            if mailbox.closed() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        });
        if let Some(fault) = changed {
            return Ok(Drew::Changed(fault));
        }
        match ended {
            Ok(()) => {
                at_hand.held = Some(drawer);
                Ok(Drew::Pages)
            }
            Err(fault @ ConvertFault::Unreachable(_)) => Err(undrawn(&fault)),
            Err(fault) => {
                if !fault.ends_worker() {
                    at_hand.held = Some(drawer);
                }
                Ok(self.ended(holder, fault))
            }
        }
    }

    fn ended(&self, holder: &PageHolder, fault: ConvertFault) -> Drew {
        if matches!(fault, ConvertFault::Changed(_)) {
            return Drew::Changed(fault);
        }
        let refused = matches!(fault, ConvertFault::Refused(_));
        let changed = if refused { rewritten(self.run.source.as_ref(), &holder.path, holder.stamp) } else { None };
        changed.map_or(Drew::Ended(fault), Drew::Changed)
    }

    fn sighted(&self, page: Result<DrawnPage, ConvertFault>) -> PageSight {
        let DrawnPage { width, height, pixels, .. } = match page {
            Ok(page) => page,
            Err(fault) => return PageSight::Undrawn(fault.to_string()),
        };
        let picture = match Picture::new(width, height, pixels) {
            Ok(picture) => picture,
            Err(Damaged) => return PageSight::Undrawn(MISSHAPEN.to_owned()),
        };
        let hash = hash_of(&picture);
        let mut shades = picture.pixels().chunks_exact(at(PIXEL_BYTES));
        let first = shades.next();
        if shades.all(|pixel| Some(pixel) == first) {
            return PageSight::Blank(hash);
        }
        PageSight::Shown { hash, picture: self.reading.room.keep(picture) }
    }

    fn doubt(
        &self,
        at_hand: &mut DrawerAtHand<'_>,
        holder: &PageHolder,
        sheet: &mut DrawingSheet,
        fault: &ConvertFault,
    ) -> Result<(), DrawingHalt> {
        let first = sheet.pages.front().map(|page| page.view);
        if std::mem::replace(&mut sheet.doubted, first) != first {
            return Ok(());
        }
        let PageHolder { path, within, .. } = holder;
        at_hand.prove(if within.is_empty() { path } else { within }, self.reading.plan.longest)?;
        let doubted = sheet.pages.pop_front().into_iter().collect();
        refuse(&self.reading.mailbox, sheet, doubted, &fault.to_string());
        let before = sheet.stops.fetch_add(1, Ordering::SeqCst);
        if before.saturating_add(1) < MOST_STOPS {
            return Ok(());
        }
        let reason = format!("{LIKE_OTHERS}: {fault}");
        let others = std::mem::take(&mut sheet.pages);
        refuse(&self.reading.mailbox, sheet, others, &reason);
        self.reading
            .mailbox
            .tell(DrawnNews::OfDocument(DocumentNews::OthersLeftOut { content: sheet.content, reason }));
        Ok(())
    }
}

fn put(mailbox: &ReaderMailbox, content: ContentHash, page: AwaitedPage, sight: PageSight) {
    mailbox.tell(DrawnNews::OfDocument(DocumentNews::Seen(PageSeen { content, page, sight })));
}

fn refuse(mailbox: &ReaderMailbox, sheet: &DrawingSheet, pages: VecDeque<AwaitedPage>, reason: &str) {
    for page in pages {
        put(mailbox, sheet.content, page, PageSight::Undrawn(reason.to_owned()));
    }
}

fn hash_of(picture: &Picture) -> ContentHash {
    let mut hashing = Hashing::default();
    hashing.add(&picture.width().to_le_bytes());
    hashing.add(picture.pixels());
    hashing.done()
}
