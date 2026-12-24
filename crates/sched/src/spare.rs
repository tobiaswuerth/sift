use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::help::{Helpers, Stint, Unfinished};
use sift_core::time::Clock;

pub use crate::signal::MOST_SPARE;
use crate::signal::{Signal, Spared, said};

const CLOSED: &str = "the pool closed before the work was done";

#[derive(Default)]
struct Left {
    open: usize,
    unrun: usize,
    broke: Option<String>,
}

struct Bunch {
    left: Mutex<Left>,
    signal: Arc<Signal>,
}

struct Offered {
    bunch: Arc<Bunch>,
    stint: Option<Stint>,
}

impl Offered {
    fn run(mut self) {
        let Some(stint) = self.stint.take() else { return };
        if let Err(payload) = catch_unwind(AssertUnwindSafe(stint)) {
            locked(&self.bunch.left).broke.get_or_insert_with(|| said(payload.as_ref()));
        }
    }
}

impl Drop for Offered {
    fn drop(&mut self) {
        let unrun = self.stint.take().map(|stint| catch_unwind(AssertUnwindSafe(|| drop(stint))));
        let mut left = locked(&self.bunch.left);
        left.open = left.open.saturating_sub(1);
        left.unrun = left.unrun.saturating_add(usize::from(unrun.is_some()));
        if let Some(Err(payload)) = unrun {
            left.broke.get_or_insert_with(|| said(payload.as_ref()));
        }
        drop(left);
        self.bunch.signal.stir();
    }
}

pub struct Spare {
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
}

impl Spare {
    pub(crate) const fn of(signal: Arc<Signal>, clock: Arc<dyn Clock>) -> Self {
        Self { signal, clock }
    }

    fn finish(&self, bunch: &Bunch, caller: u64) {
        loop {
            let mut state = locked(&self.signal.state);
            if locked(&bunch.left).open == 0 {
                return;
            }
            if let Some(own) = state.taken_back(caller) {
                drop(state);
                (own.stint)();
                continue;
            }
            self.signal.nap(state, self.clock.as_ref());
        }
    }
}

impl Helpers for Spare {
    fn hands(&self) -> usize {
        self.signal.staff().saturating_add(1)
    }

    fn share(&self, stints: Vec<Stint>) -> Result<(), Unfinished> {
        let counts = Mutex::new(Left { open: stints.len(), ..Left::default() });
        let bunch = Arc::new(Bunch { left: counts, signal: Arc::clone(&self.signal) });
        let mut state = locked(&self.signal.state);
        let caller = state.numbered();
        let offers = stints.into_iter().map(|stint| {
            let offered = Offered { bunch: Arc::clone(&bunch), stint: Some(stint) };
            Spared { caller, stint: Box::new(move || offered.run()) }
        });
        let over: Vec<Spared> = offers.filter_map(|offer| state.spared(offer)).collect();
        drop(state);
        self.signal.stir();
        for own in over {
            (own.stint)();
        }
        self.finish(&bunch, caller);
        let mut left = locked(&bunch.left);
        let ended = left.broke.take().or_else(|| (left.unrun > 0).then(|| CLOSED.to_owned()));
        ended.map_or(Ok(()), |why| Err(Unfinished { why }))
    }
}
