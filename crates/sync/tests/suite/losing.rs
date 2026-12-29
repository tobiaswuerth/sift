use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_encode::{Decoder, ModelSeam, ModelStanding, ModelTold, Outliner, Submitted, WorkerFault};
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;
use sift_testkit::looking::{FakeDecoder, FakeOutliner, decoder, outliner};
use sift_testkit::reader::{READER_GONE, ReaderFake, pictured};
use sift_testkit::seam::FakeSeam;

#[derive(Default)]
struct CallsOpen {
    waiting: Vec<Vec<u8>>,
    lost: VecDeque<Vec<u8>>,
}

impl CallsOpen {
    fn hold(&mut self, shown: &[u8]) {
        if !self.waiting.iter().any(|call| call == shown) {
            self.waiting.push(shown.to_vec());
        }
    }

    fn drop_held(&mut self, shown: &[u8]) {
        self.waiting.retain(|call| call != shown);
    }
}

pub(crate) struct WorkerCalls {
    fake: Arc<ReaderFake>,
    open: Mutex<CallsOpen>,
}

impl WorkerCalls {
    pub(crate) fn of(fake: &Arc<ReaderFake>) -> Arc<Self> {
        Arc::new(Self { fake: Arc::clone(fake), open: Mutex::default() })
    }

    fn sent(&self, open: &mut CallsOpen, page: &Picture, regions: &[OutlinedRegion]) {
        let Some(task) = regions.iter().find_map(|region| region.owed) else { return };
        let written = self.fake.written(&CropAsked { task, picture: page.clone() });
        if written.is_none() {
            open.hold(page.pixels());
        } else {
            open.drop_held(page.pixels());
        }
    }

    pub(crate) fn forget(&self) {
        *locked(&self.open) = CallsOpen::default();
    }

    pub(crate) fn let_go(&self, file: &str, number: u32) {
        let mut open = locked(&self.open);
        self.fake.let_go(file, number);
        if let Ok(page) = pictured(file, number) {
            open.drop_held(page.pixels());
        }
    }

    pub(crate) fn end_after<T>(&self, lay: impl FnOnce() -> T) -> T {
        let mut open = locked(&self.open);
        let laid = lay();
        self.fake.end();
        let waiting = std::mem::take(&mut open.waiting);
        open.lost.extend(waiting);
        laid
    }
}

type Shown = Box<dyn Fn(&Picture) -> bool + Send>;

struct TurnedPage {
    fault: WorkerFault,
    left: usize,
    which: Shown,
}

pub(crate) struct LosingOutliner {
    inner: FakeOutliner,
    calls: Arc<WorkerCalls>,
    pub(crate) pageless: AtomicBool,
    turned: Mutex<Vec<TurnedPage>>,
    looked: Mutex<Vec<u32>>,
    stood: AtomicUsize,
}

impl LosingOutliner {
    pub(crate) fn over(calls: &Arc<WorkerCalls>) -> Self {
        let (turned, looked) = (Mutex::default(), Mutex::default());
        Self {
            inner: outliner(&calls.fake),
            calls: Arc::clone(calls),
            pageless: AtomicBool::new(false),
            turned,
            looked,
            stood: AtomicUsize::new(0),
        }
    }

    pub(crate) fn turn_away(
        &self,
        fault: WorkerFault,
        times: usize,
        which: impl Fn(&Picture) -> bool + Send + 'static,
    ) {
        locked(&self.turned).push(TurnedPage { fault, left: times, which: Box::new(which) });
    }

    pub(crate) fn stood(&self) -> usize {
        self.stood.load(Ordering::SeqCst)
    }

    pub(crate) fn reach(&self) {
        locked(&self.turned).clear();
    }

    pub(crate) fn looked(&self) -> Vec<u32> {
        locked(&self.looked).clone()
    }

    fn unreached(&self, pages: &[Picture]) -> Option<WorkerFault> {
        locked(&self.looked).extend(pages.iter().map(Picture::width));
        let mut turned = locked(&self.turned);
        let turning = turned.iter_mut().find(|turning| turning.left > 0 && pages.iter().any(&turning.which))?;
        turning.left = turning.left.saturating_sub(1);
        Some(turning.fault.clone())
    }

    pub(crate) const fn seam(&self) -> &FakeSeam {
        self.inner.seam()
    }
}

impl ModelSeam for LosingOutliner {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        let standing = self.inner.standing();
        self.stood.fetch_add(1, Ordering::SeqCst);
        let roomy = standing.roomy && locked(&self.calls.open).lost.is_empty();
        ModelStanding { roomy, ..standing }
    }
}

impl Outliner for LosingOutliner {
    fn outline(&self, pages: Vec<Picture>) -> Result<Submitted<Vec<Vec<OutlinedRegion>>>, WorkerFault> {
        if let Some(fault) = self.unreached(&pages) {
            return Err(fault);
        }
        if self.pageless.load(Ordering::SeqCst) {
            return Ok(Submitted::new(|| Ok(Vec::new())));
        }
        let mut open = locked(&self.calls.open);
        let outlined = self.inner.outline(pages.clone()).and_then(Submitted::finish);
        if let Ok(found) = &outlined {
            pages.iter().zip(found).for_each(|(page, regions)| self.calls.sent(&mut open, page, regions));
        }
        drop(open);
        if matches!(outlined, Err(WorkerFault::Ended(_))) {
            self.calls.end_after(|| {});
        }
        Ok(Submitted::new(move || outlined))
    }
}

pub(crate) struct LosingDecoder {
    pub(crate) turned: Mutex<Vec<WorkerFault>>,
    pub(crate) answered: Mutex<Vec<WorkerFault>>,
    pub(crate) turned_at: Mutex<BTreeMap<Vec<u8>, Vec<WorkerFault>>>,
    pub(crate) asked: AtomicUsize,
    pub(crate) stood: AtomicUsize,
    inner: FakeDecoder,
    calls: Arc<WorkerCalls>,
}

impl LosingDecoder {
    pub(crate) const fn seam(&self) -> &FakeSeam {
        self.inner.seam()
    }

    pub(crate) fn over(calls: &Arc<WorkerCalls>) -> Self {
        Self {
            turned: Mutex::default(),
            answered: Mutex::default(),
            turned_at: Mutex::default(),
            asked: AtomicUsize::new(0),
            stood: AtomicUsize::new(0),
            inner: decoder(&calls.fake),
            calls: Arc::clone(calls),
        }
    }
}

impl ModelSeam for LosingDecoder {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        self.stood.fetch_add(1, Ordering::SeqCst);
        self.inner.standing()
    }
}

impl Decoder for LosingDecoder {
    fn write(&self, crop: CropAsked) -> Result<Submitted<PageText>, WorkerFault> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let aimed = locked(&self.turned_at).get_mut(crop.picture.pixels()).and_then(Vec::pop);
        let turned = aimed.or_else(|| locked(&self.turned).pop());
        if let Some(fault) = turned {
            return Err(fault);
        }
        let answered = locked(&self.answered).pop();
        if let Some(fault) = answered {
            return Ok(Submitted::new(move || Err(fault)));
        }
        let mut open = locked(&self.calls.open);
        let shown = crop.picture.pixels().to_vec();
        if open.lost.contains(&shown) {
            if open.lost.front() != Some(&shown) {
                return Err(WorkerFault::Crowded);
            }
            open.lost.pop_front();
            drop(self.inner.write(crop));
            return Err(WorkerFault::Ended(READER_GONE.to_owned()));
        }
        if open.waiting.contains(&shown) {
            return Err(WorkerFault::Crowded);
        }
        let written = self.inner.write(crop);
        if matches!(written, Err(WorkerFault::Crowded)) {
            open.hold(&shown);
        } else {
            open.drop_held(&shown);
        }
        written
    }
}
