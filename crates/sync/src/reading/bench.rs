use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::num::wide;
use sift_core::page::PageView;
use sift_encode::WorkerFault;
use sift_proto::page::Picture;
use sift_store::records::{PageDrawing, PageKey, ReadBy};

use super::picking::{PageFile, PlannedFile};

const PICTURE_ROOM: u64 = 64 << 20;
const PAGE_LEAST: u64 = 64 << 10;
pub(super) const PAGE_LOOK: Duration = Duration::from_millis(20);
pub(super) const PAGE_TRIES: u32 = 3;

#[derive(Clone, Copy, Default)]
pub(super) struct PageRuns {
    pub(super) ended: u32,
    pub(super) lost: u32,
}

#[derive(Clone)]
pub(super) struct PageAt {
    pub(super) file: Arc<PageFile>,
    pub(super) view: PageView,
    pub(super) runs: PageRuns,
}

impl PageRuns {
    pub(super) fn after(self, fault: &WorkerFault) -> Self {
        let ended = u32::from(matches!(fault, WorkerFault::Ended(_) | WorkerFault::Refused(_)));
        let lost = u32::from(matches!(fault, WorkerFault::Lost(_)));
        Self { ended: self.ended.saturating_add(ended), lost: self.lost.saturating_add(lost) }
    }

    pub(super) const fn reach(self, most: u32) -> bool {
        self.ended >= most || self.lost >= most
    }
}

impl PageAt {
    pub(super) fn key(&self) -> PageKey {
        PageKey { content: self.file.content, page: self.view.page, part: self.view.part }
    }

    pub(super) const fn drawn_as(&self, version: u64) -> PageDrawing {
        PageDrawing { version, area: self.view.area }
    }

    pub(super) const fn read_by(&self, by: ReadBy) -> ReadBy {
        ReadBy { task: self.view.task(), ..by }
    }

    pub(super) const fn alone(&self) -> bool {
        self.runs.reach(PAGE_TRIES.saturating_sub(1))
    }
}

pub(super) enum PageSight {
    Shown { picture: Picture, hash: ContentHash },
    Blank(ContentHash),
    Undrawn(String),
}

pub(super) struct PageDrawn {
    pub(super) at: PageAt,
    pub(super) sight: PageSight,
}

impl PageDrawn {
    fn weight(&self) -> u64 {
        match &self.sight {
            PageSight::Shown { picture, .. } => wide(picture.pixels().len()).max(PAGE_LEAST),
            PageSight::Blank(_) | PageSight::Undrawn(_) => PAGE_LEAST,
        }
    }
}

pub(super) struct PageWindow {
    pub(super) file: Arc<PageFile>,
    pub(super) pages: VecDeque<PageView>,
    pub(super) runs: PageRuns,
}

pub(super) enum DrawTask {
    Pick,
    Window(PageWindow),
}

#[derive(Default)]
enum PickState {
    #[default]
    Due,
    Busy,
    Over,
}

#[derive(Default)]
struct Tray {
    again: VecDeque<PageAt>,
    planned: VecDeque<PlannedFile>,
    picking: PickState,
    busy: usize,
    drawn: VecDeque<PageDrawn>,
    weight: u64,
    closed: bool,
}

impl Tray {
    fn task(&mut self) -> Option<DrawTask> {
        if let Some(PageAt { file, view, runs }) = self.again.pop_front() {
            self.weight = self.weight.saturating_sub(PAGE_LEAST);
            return Some(DrawTask::Window(PageWindow { file, pages: [view].into(), runs }));
        }
        while let Some(planned) = self.planned.front_mut() {
            let pages = planned.window();
            if !pages.is_empty() {
                return Some(DrawTask::Window(PageWindow {
                    file: Arc::clone(&planned.file),
                    pages,
                    runs: PageRuns::default(),
                }));
            }
            self.planned.pop_front();
        }
        if !matches!(self.picking, PickState::Due) {
            return None;
        }
        self.picking = PickState::Busy;
        Some(DrawTask::Pick)
    }

    fn bare(&self) -> bool {
        let nothing = self.again.is_empty() && self.planned.is_empty();
        nothing && !matches!(self.picking, PickState::Due) && !self.closed
    }

    fn over(&self) -> bool {
        self.bare() && self.busy == 0
    }

    fn full_for(&self, weight: u64) -> bool {
        let over = self.weight.saturating_add(weight) > PICTURE_ROOM;
        over && !self.drawn.is_empty() && !self.closed
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BenchState {
    Bare,
    Laden,
    Over,
    Closed,
}

#[derive(Default)]
pub(super) struct PageBench {
    tray: Mutex<Tray>,
    changed: Condvar,
}

pub(super) struct Closing<'a> {
    pub(super) bench: &'a PageBench,
}

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        self.bench.close();
    }
}

impl PageBench {
    pub(super) fn close(&self) {
        change(self, |tray| tray.closed = true);
    }

    pub(super) fn next(&self) -> Option<DrawTask> {
        let mut tray = locked(&self.tray);
        while !tray.closed {
            if let Some(task) = tray.task() {
                tray.busy = tray.busy.saturating_add(1);
                return Some(task);
            }
            tray = awaited(&self.changed, tray, PAGE_LOOK, |tray| tray.bare());
        }
        None
    }

    pub(super) fn plan(&self, files: Vec<PlannedFile>) {
        change(self, |tray| {
            tray.picking = if files.is_empty() { PickState::Over } else { PickState::Due };
            tray.planned.extend(files);
        });
    }

    pub(super) fn put(&self, page: PageDrawn) {
        let weight = page.weight();
        let mut tray = locked(&self.tray);
        while tray.full_for(weight) {
            tray = awaited(&self.changed, tray, PAGE_LOOK, |tray| tray.full_for(weight));
        }
        tray.weight = tray.weight.saturating_add(weight);
        tray.drawn.push_back(page);
        drop(tray);
        self.changed.notify_all();
    }

    pub(super) fn finish(&self) {
        change(self, |tray| tray.busy = tray.busy.saturating_sub(1));
    }

    pub(super) fn repeat(&self, page: PageAt) {
        change(self, |tray| {
            tray.weight = tray.weight.saturating_add(PAGE_LEAST);
            tray.again.push_back(page);
        });
    }

    pub(super) fn leave(&self, file: &Arc<PageFile>) -> Vec<PageView> {
        let mut tray = locked(&self.tray);
        let place = tray.planned.iter().position(|planned| Arc::ptr_eq(&planned.file, file));
        let planned = place.and_then(|place| tray.planned.remove(place));
        drop(tray);
        planned.map_or_else(Vec::new, PlannedFile::rest)
    }

    pub(super) fn take(&self, at_work: usize) -> Option<PageDrawn> {
        let mut tray = locked(&self.tray);
        let page = tray.drawn.pop_front_if(|page| at_work == 0 || !page.at.alone())?;
        tray.weight = tray.weight.saturating_sub(page.weight());
        drop(tray);
        self.changed.notify_all();
        Some(page)
    }

    pub(super) fn state(&self) -> BenchState {
        let tray = locked(&self.tray);
        match tray.drawn.is_empty() {
            _ if tray.closed => BenchState::Closed,
            false => BenchState::Laden,
            true if tray.over() => BenchState::Over,
            true => BenchState::Bare,
        }
    }

    pub(super) fn rest(&self) {
        let idle = |tray: &mut Tray| tray.drawn.is_empty() && !tray.closed && !tray.over();
        let tray = awaited(&self.changed, locked(&self.tray), PAGE_LOOK, idle);
        drop(tray);
    }
}

fn change(bench: &PageBench, change: impl FnOnce(&mut Tray)) {
    change(&mut locked(&bench.tray));
    bench.changed.notify_all();
}
