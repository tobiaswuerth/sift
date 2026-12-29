use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_store::clock::SystemClock;

const UNTIL_AT_MOST: Duration = Duration::from_secs(9);

pub fn until(holds: impl Fn() -> bool) {
    until_within(UNTIL_AT_MOST, holds);
}

pub fn until_within(most: Duration, holds: impl Fn() -> bool) {
    let system = SystemClock::default();
    let began = system.now();
    while !holds() {
        assert!(system.now().since(began) < most, "what the test waits for did not come to hold in time");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[derive(Default)]
pub struct Still {
    nanos: AtomicU64,
}

impl Still {
    pub fn advance(&self, span: Duration) {
        let now = Moment::at(self.nanos.load(Ordering::SeqCst)).after(span);
        self.nanos.store(now.nanos(), Ordering::SeqCst);
    }
}

impl Clock for Still {
    fn now(&self) -> Moment {
        Moment::at(self.nanos.load(Ordering::SeqCst))
    }

    fn rest(&self, span: Duration) {
        self.advance(span);
    }
}

pub type Occurrence = Box<dyn FnOnce() + Send>;

pub struct Eventful {
    still: Still,
    event: Mutex<Option<Occurrence>>,
}

impl Eventful {
    #[must_use]
    pub fn at_first_rest(event: Occurrence) -> Self {
        Self { still: Still::default(), event: Mutex::new(Some(event)) }
    }
}

impl Clock for Eventful {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
        let event = locked(&self.event).take();
        if let Some(event) = event {
            event();
        }
    }
}

#[derive(Default)]
pub struct Ticking {
    nanos: AtomicU64,
    step: AtomicU64,
}

impl Ticking {
    pub fn tick(&self, step: Duration) {
        self.step.store(Moment::default().after(step).nanos(), Ordering::SeqCst);
    }
}

impl Clock for Ticking {
    fn now(&self) -> Moment {
        Moment::at(self.nanos.fetch_add(self.step.load(Ordering::SeqCst), Ordering::SeqCst))
    }

    fn rest(&self, span: Duration) {
        self.nanos.fetch_add(Moment::default().after(span).nanos(), Ordering::SeqCst);
    }
}

#[derive(Default)]
pub struct Counting {
    reads: AtomicU64,
}

impl Counting {
    pub fn reads(&self) -> u64 {
        self.reads.load(Ordering::SeqCst)
    }
}

impl Clock for Counting {
    fn now(&self) -> Moment {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Moment::default()
    }

    fn rest(&self, _span: Duration) {}
}

pub struct Together {
    still: Still,
    working: AtomicUsize,
    rests: AtomicU64,
}

impl Together {
    #[must_use]
    pub fn of(working: usize) -> Self {
        Self { still: Still::default(), working: AtomicUsize::new(working), rests: AtomicU64::new(0) }
    }

    pub fn leave(&self) {
        self.working.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn rests(&self) -> u64 {
        self.rests.load(Ordering::SeqCst)
    }
}

impl Clock for Together {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.rests.fetch_add(1, Ordering::SeqCst);
        if self.working.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.still.rest(span);
        } else {
            std::thread::yield_now();
        }
        self.working.fetch_add(1, Ordering::SeqCst);
    }
}
