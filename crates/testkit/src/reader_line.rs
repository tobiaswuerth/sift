use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::reader::PageWorker;
use sift_encode::{PageReader, Running, WorkerPatience};
use sift_sync::promise::{Lent, Promised};

use crate::reader::ReaderFake;

#[derive(Default)]
pub struct LineRecall {
    why: Mutex<Option<String>>,
    heeded: AtomicBool,
}

impl LineRecall {
    pub fn begin(&self, why: &str) {
        *locked(&self.why) = Some(why.to_owned());
    }

    pub fn end(&self) {
        *locked(&self.why) = None;
    }

    pub fn heeded(&self) -> bool {
        self.heeded.load(Ordering::SeqCst)
    }

    fn told(&self) -> Option<String> {
        let why = locked(&self.why).clone();
        self.heeded.fetch_or(why.is_some(), Ordering::SeqCst);
        why
    }
}

pub struct ReaderLine {
    fake: ReaderFake,
    patience: WorkerPatience,
    serving: Mutex<Option<Arc<PageWorker>>>,
    started: AtomicU64,
    recall: LineRecall,
    next: Mutex<Option<NextWorker>>,
    put_off: AtomicU64,
}

pub enum Following {
    Fails(String),
    Loads,
}

struct NextWorker {
    from: u64,
    following: Following,
}

impl ReaderLine {
    #[must_use]
    pub fn of(fake: ReaderFake, patience: WorkerPatience) -> Self {
        let (serving, next, recall) = (Mutex::default(), Mutex::default(), LineRecall::default());
        let (started, put_off) = (AtomicU64::new(0), AtomicU64::new(0));
        Self { fake, patience, serving, started, recall, next, put_off }
    }

    pub const fn fake(&self) -> &ReaderFake {
        &self.fake
    }

    pub const fn recall(&self) -> &LineRecall {
        &self.recall
    }

    pub fn leave(&self) {
        *locked(&self.serving) = None;
    }

    pub fn plan(&self, from: u64, following: Following) {
        *locked(&self.next) = Some(NextWorker { from, following });
    }

    pub fn put_off(&self) -> u64 {
        self.put_off.load(Ordering::SeqCst)
    }

    pub fn started(&self) -> u64 {
        self.started.load(Ordering::SeqCst)
    }
}

impl Promised<dyn PageReader> for ReaderLine {
    fn lent(&self, _patience: Duration) -> Lent<dyn PageReader> {
        let mut serving = locked(&self.serving);
        if let Some(whole) = serving.as_ref().filter(|worker| worker.broken().is_none()) {
            let lent: Arc<dyn PageReader> = Arc::<PageWorker>::clone(whole);
            return Lent::Ready(lent);
        }
        let next = locked(&self.next);
        match next.as_ref().filter(|next| next.from <= self.started()).map(|next| &next.following) {
            Some(Following::Fails(why)) => return Lent::Failed(why.clone()),
            Some(Following::Loads) => {
                self.put_off.fetch_add(1, Ordering::SeqCst);
                return Lent::Loading;
            }
            None => {}
        }
        drop(next);
        let worker = match self.fake.worker(&self.patience) {
            Ok(worker) => Arc::new(worker),
            Err(why) => return Lent::Failed(why.to_string()),
        };
        self.started.fetch_add(1, Ordering::SeqCst);
        *serving = Some(Arc::clone(&worker));
        let lent: Arc<dyn PageReader> = worker;
        Lent::Ready(lent)
    }

    fn recalled(&self) -> Option<String> {
        self.recall.told()
    }
}
