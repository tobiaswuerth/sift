use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::page::PageTask;
use sift_model::reading_folder::ReadingFolder;
use sift_proto::message::{Message, Model, ModelWork};
use sift_proto::page::Picture;
use sift_proto::reading::{PageAtWork, PageMessage, PageText, ReadingPlaces};
use sift_sched::pool::detach;
use sift_tls::trust::Trusted;

use crate::calls::{self, Greeting, refused};
use crate::ends::{Behind, Ends, Wires};
use crate::fault::WorkerFault;
use crate::link::{Receipt, WorkerPatience};
use crate::role::{Forthcoming, PageReader, Running, Submitted, Urgency};
use crate::worker::{Launched, Program, RemoteWorker, WorkerLoad};

const LOOK_AGAIN: Duration = Duration::from_millis(100);
const AT_ONCE: Urgency = Urgency::Within(Duration::ZERO);
const NO_READER: &str = "the worker's model reads no pages: start it with the package of a reading model";

pub struct PageWorker {
    ends: Arc<Ends>,
    model: Model,
    places: ReadingPlaces,
    calls: AtomicU64,
}

impl PageWorker {
    pub fn start(program: &Program, model: &ReadingFolder, patience: &WorkerPatience) -> Result<Self, WorkerFault> {
        let Launched { wires, child } = program.launched(WorkerLoad::Reading(model))?;
        let behind = Behind { child: Some(child), remote: None };
        let greeting = Greeting { model: model.name(), token: "", allowance: None };
        Self::greeted(&greeting, Ends::open(wires, behind, patience.clone(), &detach)?)
    }

    pub fn joined(
        remote: &RemoteWorker,
        model: &ReadingFolder,
        trusted: &Trusted,
        patience: &WorkerPatience,
    ) -> Result<Self, WorkerFault> {
        let greeting = Greeting { model: model.name(), token: remote.token(), allowance: None };
        Self::greeted(&greeting, remote.called(trusted, patience, &detach)?)
    }

    pub fn attended(wires: Wires, greeting: &Greeting<'_>, patience: &WorkerPatience) -> Result<Self, WorkerFault> {
        Self::greeted(greeting, Ends::open(wires, Behind::default(), patience.clone(), &detach)?)
    }

    fn greeted(greeting: &Greeting<'_>, ends: Ends) -> Result<Self, WorkerFault> {
        let model = calls::greet(&ends, greeting)?;
        let ModelWork::Reads(places) = model.work else { return Err(refused(NO_READER)) };
        Ok(Self { ends: Arc::new(ends), model, places, calls: AtomicU64::new(1) })
    }
}

impl Running for PageWorker {
    fn model(&self) -> &Model {
        &self.model
    }

    fn broken(&self) -> Option<WorkerFault> {
        self.ends.link.broken()
    }
}

impl PageReader for PageWorker {
    fn places(&self) -> ReadingPlaces {
        self.places
    }

    fn look(&self, task: PageTask, picture: Picture) -> Result<Submitted<PageText>, WorkerFault> {
        let id = self.calls.fetch_add(1, Ordering::Relaxed);
        let look = Message::Page(PageMessage::Look { id, task, picture });
        let receipt = calls::send_request(&self.ends, id, look)?;
        Ok(Submitted::forthcoming(PageOut { ends: Arc::clone(&self.ends), receipt }))
    }

    fn at_work(&self) -> Vec<PageAtWork> {
        self.ends.link.at_work()
    }
}

struct PageOut {
    ends: Arc<Ends>,
    receipt: Receipt,
}

impl Forthcoming<PageText> for PageOut {
    fn arrived(&self, patience: Duration) -> bool {
        self.receipt.arrived(patience)
    }

    fn finish(self: Box<Self>) -> Result<PageText, WorkerFault> {
        while !self.receipt.arrived(LOOK_AGAIN) {}
        calls::seen(calls::receive_answer(&self.ends, self.receipt, AT_ONCE)?)
    }
}
