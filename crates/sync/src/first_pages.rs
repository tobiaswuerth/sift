use std::sync::Mutex;

use sift_core::held::locked;

use crate::plan::ReaderGiven;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FirstHold {
    ToCome,
    Came,
    Told,
}

pub(crate) struct FirstPages {
    first: Mutex<FirstHold>,
}

impl FirstPages {
    pub(crate) const fn of(reading: &ReaderGiven) -> Self {
        let first = if matches!(reading, ReaderGiven::Ready(_)) { FirstHold::ToCome } else { FirstHold::Told };
        Self { first: Mutex::new(first) }
    }

    pub(crate) fn come(&self) {
        let mut first = locked(&self.first);
        if *first == FirstHold::ToCome {
            *first = FirstHold::Came;
        }
    }

    pub(crate) fn tell(&self) -> bool {
        let mut first = locked(&self.first);
        let came = *first == FirstHold::Came;
        if came {
            *first = FirstHold::Told;
        }
        came
    }
}
