use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::page::PageTask;
use sift_encode::PageReader;
use sift_index::collection::{Collection, retried};
use sift_sched::pool::{Alongside, alongside};
use sift_store::failure::Failure;
use sift_store::pages::shortest;
use sift_store::records::ReadBy;

use crate::plan::ReadingPlan;
use crate::promise::{Lent, Loan};
use crate::report::{PagesHeard, PagesReport};
use crate::source::Source;
use crate::sync::{forsaken, working};

mod picking;
mod bench;
mod halt;
mod at_hand;
mod drawing;
mod keeping;
mod witness;
mod desk;

use bench::{Closing, PAGE_LOOK, PageBench};
use desk::{Doubts, ReadingDesk};
use drawing::Drawing;
use halt::ReadingHalt;
use keeping::Keeping;
use picking::Picker;

pub struct PagesErrand<'a> {
    pub collection: &'a Collection,
    pub source: &'a dyn Source,
    pub plan: &'a ReadingPlan,
    pub hear: &'a (dyn Fn(PagesHeard) + Sync),
}

impl PagesErrand<'_> {
    pub fn read(&self) -> Result<PagesReport, Failure> {
        let told = Mutex::new(PagesReport::default());
        let lost =
            |ended: &Result<Option<String>, Failure>| ended.as_ref().is_err_and(|lost| forsaken(self.collection, lost));
        let ended = retried(|| self.carried_out(&told), lost)?;
        let told = locked(&told).clone();
        Ok(PagesReport { ended, ..told })
    }

    fn waits(&self) -> Result<bool, Failure> {
        let snapshot = self.collection.snapshot();
        let manifest = snapshot.manifest();
        if manifest.totals.waiting.pages > 0 || !manifest.lacking {
            return Ok(manifest.totals.waiting.pages > 0);
        }
        Ok(!shortest(snapshot.pages(), self.collection.working(), 1, &|_| false)?.is_empty())
    }

    fn carried_out(&self, told: &Mutex<PagesReport>) -> Result<Option<String>, Failure> {
        if !self.waits()? {
            return Ok(None);
        }
        let loan = Loan::of(&self.plan.reader);
        let reader = match lent(&loan) {
            ReadingModel::Here(reader) => reader,
            ReadingModel::Withheld(why) => return Ok(Some(why)),
        };
        let by = ReadBy { model: reader.model().weights, longest: reader.places().longest, task: PageTask::Page };
        let (collection, bench) = (self.collection, PageBench::default());
        let drawing = Drawing {
            bench: &bench,
            picker: Picker { collection, by, taken: Mutex::new(HashSet::new()) },
            source: self.source,
            open: self.plan.drawers.open.as_ref(),
            by,
            left: Mutex::default(),
        };
        let desk = ReadingDesk {
            bench: &bench,
            loan: &loan,
            reader,
            keeping: Keeping::new(collection, by, self.plan.drawers.version, told),
            hear: self.hear,
            at_reader: Vec::new(),
            doubts: Doubts::default(),
            heard: collection.clock().now(),
        };
        let jobs = (0..self.plan.drawers.count.max(1)).map(|_| || drawing.draw()).collect();
        let Alongside { jobs, main } = alongside(&working("draw", collection), jobs, |refused| {
            let closing = Closing { bench: &bench };
            let ended = refused.map_or_else(|| desk.read(), |lost| Ok(Some(lost.to_string())));
            drop(closing);
            ended
        });
        let mut ended = main?;
        for job in jobs {
            let halted = job.unwrap_or_else(|lost| Err(ReadingHalt::Said(lost.to_string())));
            match halted {
                Ok(()) => {}
                Err(ReadingHalt::Said(why)) => ended = ended.or(Some(why)),
                Err(ReadingHalt::Store(failure)) => return Err(failure),
            }
        }
        let left = locked(&drawing.left).take();
        let mut told = locked(told);
        if left.is_some() {
            told.left = left;
        }
        Ok(ended)
    }
}

enum ReadingModel {
    Here(Arc<dyn PageReader>),
    Withheld(String),
}

fn lent(loan: &Loan<dyn PageReader>) -> ReadingModel {
    loop {
        if let Some(why) = loan.recalled() {
            return ReadingModel::Withheld(why);
        }
        match loan.asked(PAGE_LOOK) {
            Lent::Ready(reader) => return ReadingModel::Here(reader),
            Lent::Loading => {}
            Lent::Failed(why) => return ReadingModel::Withheld(why),
        }
    }
}
