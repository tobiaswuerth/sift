use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};

pub fn until(holds: impl Fn() -> bool) {
    while !holds() {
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
