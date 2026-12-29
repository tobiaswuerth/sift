use std::sync::Mutex;
use std::sync::atomic::Ordering;

use sift_core::held::locked;
use sift_encode::{LinkLost, WorkerFault};

use crate::losses::several;
use crate::page_reading::PageReading;
use crate::report::{AgentLosses, Heard};

pub(super) struct LinksLost<'a> {
    reading: &'a PageReading,
    hear: &'a (dyn Fn(Heard) + Sync),
    last: Mutex<Option<LinkLost>>,
}

impl<'a> LinksLost<'a> {
    pub(super) fn of(reading: &'a PageReading, hear: &'a (dyn Fn(Heard) + Sync)) -> Self {
        Self { reading, hear, last: Mutex::default() }
    }

    pub(super) fn note(&self, fault: &WorkerFault) {
        let WorkerFault::Lost(link) = fault else { return };
        let mut last = locked(&self.last);
        if last.as_ref().is_none_or(|last| last.link < link.link) {
            *last = Some(link.clone());
            drop(last);
            self.reading.links_lost.fetch_add(1, Ordering::SeqCst);
            (self.hear)(Heard::LinkLost);
        }
    }

    pub(super) fn told(&self, times: u32) -> Option<AgentLosses> {
        several(&locked(&self.last).as_ref()?.agent, times)
    }
}
