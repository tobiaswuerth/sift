use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use sift_convert::{ConvertFault, FILE_CHANGED};
use sift_core::hash::{ContentHash, Hashing};
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::page::PageView;
use sift_core::wire::Damaged;
use sift_proto::converting::Sent;
use sift_proto::page::{DrawnPage, PIXEL_BYTES, PagesWanted, Picture};
use sift_store::records::ReadBy;

use super::at_hand::{DrawerAtHand, undrawn};
use super::bench::{BenchState, Closing, DrawTask, PageAt, PageBench, PageDrawn, PageRuns, PageSight, PageWindow};
use super::halt::ReadingHalt;
use super::picking::{PageFile, Picker};
use crate::converting::rewritten;
use crate::placing::PageHolder;
use crate::plan::OpenDrawer;
use crate::source::Source;
use crate::stages::MOST_FILE;
use crate::standing::UNSETTLED;

const MOST_STOPS: u32 = 8;
const MISSHAPEN: &str = "was drawn as something that is no picture";
const LIKE_OTHERS: &str = "is left out, as 8 pages of its file before it stopped the convert worker";
const UNSETTLED_FILE: &str =
    "is not read to its end, or holds something that could not be read: its pages wait for a sync that does";

pub(super) struct Drawing<'a> {
    pub(super) bench: &'a PageBench,
    pub(super) picker: Picker<'a>,
    pub(super) source: &'a dyn Source,
    pub(super) open: &'a OpenDrawer,
    pub(super) by: ReadBy,
    pub(super) left: Mutex<Option<String>>,
}

struct PagesLeft {
    file: Arc<PageFile>,
    pages: VecDeque<PageView>,
    runs: PageRuns,
    doubted: Option<PageView>,
}

enum Drew {
    Pages,
    Changed(String),
    Ended(ConvertFault),
}

impl Drawing<'_> {
    pub(super) fn draw(&self) -> Result<(), ReadingHalt> {
        let closing = Closing { bench: self.bench };
        let mut drawer = DrawerAtHand { open: self.open, held: None };
        while let Some(task) = self.bench.next() {
            match task {
                DrawTask::Pick => self.bench.plan(self.picker.planned()?),
                DrawTask::Window(window) => self.window(&mut drawer, window)?,
            }
            self.bench.finish();
        }
        drop(closing);
        Ok(())
    }

    fn window(&self, at_hand: &mut DrawerAtHand<'_>, window: PageWindow) -> Result<(), ReadingHalt> {
        let PageWindow { file, pages, runs } = window;
        let mut sheet = PagesLeft { file: Arc::clone(&file), pages, runs, doubted: None };
        let mut reason = None;
        for holder in &file.holders {
            match self.drawn_from(at_hand, holder, &mut sheet)? {
                Some(changed) => reason = Some(format!("`{}` {changed}", holder.path)),
                None => return Ok(()),
            }
        }
        self.bench.leave(&file);
        let mut left = locked(&self.left);
        *left = left.take().or(reason);
        Ok(())
    }

    fn drawn_from(
        &self,
        at_hand: &mut DrawerAtHand<'_>,
        holder: &PageHolder,
        sheet: &mut PagesLeft,
    ) -> Result<Option<String>, ReadingHalt> {
        while !sheet.pages.is_empty() && self.bench.state() != BenchState::Closed {
            let sent = match self.sent(holder) {
                Ok(sent) => sent,
                Err(changed) => return Ok(Some(changed.to_string())),
            };
            match self.asked(at_hand, holder, &sent, sheet)? {
                Drew::Pages => return Ok(None),
                Drew::Changed(changed) => return Ok(Some(changed)),
                Drew::Ended(ConvertFault::Refused(reason)) => {
                    let all = std::mem::take(&mut sheet.pages);
                    self.refuse(sheet, all, &reason);
                }
                Drew::Ended(fault) => self.doubt(at_hand, holder, sheet, &fault)?,
            }
        }
        Ok(None)
    }

    fn sent(&self, holder: &PageHolder) -> Result<Sent, ConvertFault> {
        let PageHolder { path, stamp, .. } = holder;
        if *stamp == UNSETTLED {
            return Err(ConvertFault::Changed(UNSETTLED_FILE.to_owned()));
        }
        let changed = || ConvertFault::Changed(FILE_CHANGED.to_owned());
        if stamp.size > MOST_FILE {
            rewritten(self.source, path, *stamp).map_or(Ok(()), Err)?;
            let local = self.source.local(path).ok_or_else(changed)?;
            return Ok(Sent::Path { path: local.to_string_lossy().into_owned(), size: stamp.size });
        }
        let read = self.source.read(path, 0, MOST_FILE);
        let read = read.map_err(|failure| ConvertFault::Changed(failure.to_string()))?;
        if read.stamp == *stamp { Ok(Sent::Bytes(read.bytes)) } else { Err(changed()) }
    }

    fn asked(
        &self,
        at_hand: &mut DrawerAtHand<'_>,
        holder: &PageHolder,
        sent: &Sent,
        sheet: &mut PagesLeft,
    ) -> Result<Drew, ReadingHalt> {
        let drawer = at_hand.take()?;
        let within = holder.within.clone();
        let wanted = PagesWanted { within, pages: sheet.pages.iter().copied().collect(), longest: self.by.longest };
        let (mut changed, mut unchecked) = (None, matches!(sent, Sent::Path { .. }));
        let ended = drawer.draw(&holder.path, sent, &wanted, &mut |view, page| {
            if std::mem::take(&mut unchecked) {
                changed = rewritten(self.source, &holder.path, holder.stamp);
            }
            if changed.is_some() {
                return ControlFlow::Break(());
            }
            sheet.pages.pop_front();
            self.put(sheet, *view, self.sight(view, page));
            if self.bench.state() == BenchState::Closed { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        });
        if let Some(changed) = changed {
            return Ok(Drew::Changed(changed.to_string()));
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
        if let ConvertFault::Changed(changed) = fault {
            return Drew::Changed(changed);
        }
        let refused = matches!(fault, ConvertFault::Refused(_));
        let changed = if refused { rewritten(self.source, &holder.path, holder.stamp) } else { None };
        changed.map_or(Drew::Ended(fault), |changed| Drew::Changed(changed.to_string()))
    }

    fn put(&self, sheet: &PagesLeft, view: PageView, sight: PageSight) {
        let at = PageAt { file: Arc::clone(&sheet.file), view, runs: sheet.runs };
        self.bench.put(PageDrawn { at, sight });
    }

    fn refuse(&self, sheet: &PagesLeft, pages: VecDeque<PageView>, reason: &str) {
        for view in pages {
            self.put(sheet, view, PageSight::Undrawn(reason.to_owned()));
        }
    }

    fn doubt(
        &self,
        at_hand: &mut DrawerAtHand<'_>,
        holder: &PageHolder,
        sheet: &mut PagesLeft,
        fault: &ConvertFault,
    ) -> Result<(), ReadingHalt> {
        let first = sheet.pages.front().copied();
        if std::mem::replace(&mut sheet.doubted, first) != first {
            return Ok(());
        }
        let PageHolder { path, within, .. } = holder;
        at_hand.prove(if within.is_empty() { path } else { within }, self.by.longest)?;
        let doubted = sheet.pages.pop_front().into_iter().collect();
        self.refuse(sheet, doubted, &fault.to_string());
        if sheet.file.stops.fetch_add(1, Ordering::Relaxed).saturating_add(1) >= MOST_STOPS {
            let mut others = std::mem::take(&mut sheet.pages);
            others.extend(self.bench.leave(&sheet.file));
            self.refuse(sheet, others, &format!("{LIKE_OTHERS}: {fault}"));
        }
        Ok(())
    }

    fn sight(&self, view: &PageView, page: Result<DrawnPage, ConvertFault>) -> PageSight {
        let DrawnPage { width, height, pixels, .. } = match page {
            Ok(page) => page,
            Err(fault) => return PageSight::Undrawn(fault.to_string()),
        };
        match Picture::new(width, height, pixels) {
            Ok(picture) => seen(ReadBy { task: view.task(), ..self.by }, picture),
            Err(Damaged) => PageSight::Undrawn(MISSHAPEN.to_owned()),
        }
    }
}

fn seen(by: ReadBy, picture: Picture) -> PageSight {
    let hash = shown_by(by, &picture);
    let mut pixels = picture.pixels().chunks_exact(at(PIXEL_BYTES));
    let first = pixels.next();
    if pixels.all(|pixel| Some(pixel) == first) { PageSight::Blank(hash) } else { PageSight::Shown { picture, hash } }
}

fn shown_by(by: ReadBy, picture: &Picture) -> ContentHash {
    let mut hashing = Hashing::default();
    hashing.add(by.model.bytes());
    hashing.add(&[by.task.tag()]);
    hashing.add(&picture.width().to_le_bytes());
    hashing.add(picture.pixels());
    hashing.done()
}
