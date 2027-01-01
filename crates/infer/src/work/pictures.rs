use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::{fmt, io};

use sift_proto::calls::CropAsked;
use sift_sched::pool::{Lost, spawned, unbroken};

use crate::session::Breakdown;
use crate::work::desk::CropJob;
use crate::work::page_desk::{PageJob, PageMade};

pub const MODEL_NOT_HELD: &str = "the worker does not hold that model";
const PICTURE_THREAD: &str = "sift-model-picture";

pub enum PictureJob {
    Page(PageJob),
    Crop(CropJob),
}

pub enum PictureMade {
    Page(PageMade),
    Crop(CropAsked),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureRefused {
    NotHeld,
    OtherWork,
    PagesAtOnce,
    CropsAtOnce,
    Unfit,
    Full,
}

impl fmt::Display for PictureRefused {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(match self {
            Self::NotHeld => MODEL_NOT_HELD,
            Self::OtherWork => "the model does not do the work that was asked of it",
            Self::PagesAtOnce => "the layout model takes one page a call",
            Self::CropsAtOnce => "a decoder takes one crop a call",
            Self::Unfit => "the decoder does not take a crop of that size",
            Self::Full => "the worker holds more pictures than its agent may send ahead",
        })
    }
}

impl std::error::Error for PictureRefused {}

#[derive(Debug)]
pub enum PictureFault {
    Refused(PictureRefused),
    Unfit(Breakdown),
    Broke(Lost),
}

pub struct PictureDone {
    pub call: u64,
    pub made: Result<PictureMade, PictureFault>,
}

pub type PictureWork = Box<dyn FnOnce() + Send>;
pub type PictureStart = Arc<dyn Fn(PictureWork) -> io::Result<()> + Send + Sync>;
pub type PictureMaking = Arc<dyn Fn(PictureJob) -> Result<PictureMade, PictureFault> + Send + Sync>;
pub type PictureHearing = Arc<dyn Fn(PictureDone) + Send + Sync>;

#[derive(Clone)]
pub struct PictureMeans {
    pub start: PictureStart,
    pub make: PictureMaking,
}

pub struct PictureHands {
    waiting: VecDeque<PictureJob>,
    making: BTreeMap<u64, u32>,
    running: usize,
    most: usize,
    means: PictureMeans,
    hearing: PictureHearing,
}

impl fmt::Display for PictureFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refused) => refused.fmt(shown),
            Self::Unfit(breakdown) => breakdown.fmt(shown),
            Self::Broke(lost) => lost.fmt(shown),
        }
    }
}

impl std::error::Error for PictureFault {}

impl PictureJob {
    const fn call(&self) -> u64 {
        match self {
            Self::Page(job) => job.call(),
            Self::Crop(job) => job.call,
        }
    }

    fn made(self) -> Result<PictureMade, PictureFault> {
        match self {
            Self::Page(job) => job.done().map(PictureMade::Page).map_err(PictureFault::Unfit),
            Self::Crop(job) => job.done().map(PictureMade::Crop).map_err(PictureFault::Unfit),
        }
    }

    fn done(self, make: &PictureMaking) -> PictureDone {
        let call = self.call();
        let prepared = unbroken(|| make(self)).unwrap_or_else(|lost| Err(PictureFault::Broke(lost)));
        PictureDone { call, made: prepared }
    }
}

impl PictureMeans {
    #[must_use]
    pub fn threads() -> Self {
        let start = |work: PictureWork| spawned(PICTURE_THREAD, work).map(drop);
        Self { start: Arc::new(start), make: Arc::new(PictureJob::made) }
    }
}

impl PictureHands {
    #[must_use]
    pub const fn new(most: usize, means: PictureMeans, hearing: PictureHearing) -> Self {
        Self { waiting: VecDeque::new(), making: BTreeMap::new(), running: 0, most, means, hearing }
    }

    #[must_use]
    pub fn held_for(&self, model: u32) -> usize {
        self.making.values().filter(|of| **of == model).count()
    }

    pub fn begin(&mut self, model: u32, job: PictureJob) -> io::Result<()> {
        self.making.insert(job.call(), model);
        self.waiting.push_back(job);
        self.start()
    }

    pub fn land(&mut self, call: u64) -> io::Result<Option<u32>> {
        self.running = self.running.saturating_sub(1);
        let of = self.making.remove(&call);
        self.start().map(|()| of)
    }

    pub fn leave(&mut self, model: u32) -> Vec<u64> {
        let left: Vec<u64> = self.making.extract_if(.., |_, of| *of == model).map(|(call, _)| call).collect();
        self.waiting.retain(|job| !left.contains(&job.call()));
        left
    }

    fn start(&mut self) -> io::Result<()> {
        while self.running < self.most
            && let Some(job) = self.waiting.pop_front()
        {
            let (make, hearing) = (Arc::clone(&self.means.make), Arc::clone(&self.hearing));
            (self.means.start)(Box::new(move || hearing(job.done(&make))))?;
            self.running = self.running.saturating_add(1);
        }
        Ok(())
    }
}
