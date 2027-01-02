use std::path::Path;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::prepared_record::{PreparedFor, PreparedFound, PreparedRecord, PreparingDone, prepared_found};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::session::{Breakdown, Preparing};

const MADE_ANEW: &str = "what had been prepared of it for this device was cleared and prepared anew";
const UNRECORDED: &str =
    "what was prepared of it for this device could not be recorded, so its next load prepares it again";

pub struct PreparedOn<'a> {
    pub files: &'a dyn Files,
    pub folder: &'a Path,
    pub made_for: &'a PreparedFor,
    pub clock: &'a dyn Clock,
    pub deadline: &'a dyn Fn() -> Deadline,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PreparedOpened<T> {
    pub opened: T,
    pub notes: Vec<String>,
}

const fn unreadable(failure: Failure) -> Breakdown {
    Breakdown::Unrecorded(Unfit::Unreadable(failure))
}

impl PreparedOn<'_> {
    fn blamed(&self, record: &PreparedRecord, fault: Breakdown) -> Result<String, Breakdown> {
        if fault.disproves() {
            return Ok(fault.to_string());
        }
        match record.altered(self.files, self.folder, (self.deadline)()) {
            Ok(Some(what)) => Ok(format!("{what} ({fault})")),
            Ok(None) => Err(fault),
            Err(failure) => Err(Breakdown::Uncompared { fault: Box::new(fault), failure }),
        }
    }

    fn record(&self, took: Duration) -> Result<(), Failure> {
        let done = PreparingDone { made_for: self.made_for.clone(), took };
        PreparedRecord::of(self.files, self.folder, done, (self.deadline)())?.keep(self.files, self.folder)
    }

    fn clear(&self) -> Result<(), Breakdown> {
        self.files.erase(self.folder).map_err(unreadable)
    }
}

pub fn kept_or_anew<T>(
    on: &PreparedOn<'_>,
    open: impl Fn(Preparing) -> Result<T, Breakdown>,
) -> Result<PreparedOpened<T>, Breakdown> {
    let why = match prepared_found(on.files, on.folder, on.made_for, (on.deadline)()).map_err(unreadable)? {
        PreparedFound::Nothing => None,
        PreparedFound::Amiss(why) => Some(why),
        PreparedFound::Whole(record) => match open(Preparing::Kept) {
            Ok(opened) => return Ok(PreparedOpened { opened, notes: Vec::new() }),
            Err(fault) => Some(on.blamed(&record, fault)?),
        },
    };
    let began = on.clock.now();
    let cleared = why.as_ref().map_or(Ok(()), |_| on.clear());
    let anew = cleared.and_then(|()| open(Preparing::Anew));
    let opened = match (anew, &why) {
        (Ok(opened), _) => opened,
        (Err(fault), None) => return Err(fault),
        (Err(fault), Some(why)) => return Err(Breakdown::Anew { why: why.clone(), fault: Box::new(fault) }),
    };
    let unrecorded = on.record(on.clock.now().since(began)).err().map(|failure| format!("{UNRECORDED}: {failure}"));
    let renewed = why.map(|why| format!("{MADE_ANEW}: {why}"));
    Ok(PreparedOpened { opened, notes: renewed.into_iter().chain(unrecorded).collect() })
}
