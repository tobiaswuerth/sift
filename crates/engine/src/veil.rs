use sift_search::answer::LACKING;
use sift_sync::{FilesLeft, NamedFiles, WithoutRoom};

use crate::access::Granted;
use crate::fault::Fault;
use crate::page_reply::{PagesReading, PagesTold};
use crate::reply::{Described, Reply, STOPPED_READING, STOPPED_SYNC, SYNCED_THERE, Synced};

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const UNOPENED: &str = "its store could not be opened: `sift status` says why and what to do";
const NOTED_AFAR: &str = "was answered with a note where it is served: whoever runs that sift can see it";

const TOLD: [&str; 3] = [LACKING, STOPPED_SYNC, STOPPED_READING];

pub(crate) fn said(reach: &Granted, fault: &Fault) -> String {
    match (reach, fault) {
        (Granted::Everything, _) | (Granted::Scoped { .. }, Fault::Misasked(_)) => fault.to_string(),
        (Granted::Scoped { .. }, Fault::Refused(_) | Fault::Failed(_) | Fault::Unreachable(_)) => UNTOLD.to_owned(),
    }
}

pub(crate) fn unopened() -> Fault {
    Fault::Failed(UNOPENED.to_owned())
}

pub(crate) fn said_afar(reach: &Granted, fault: &Fault) -> String {
    if matches!(reach, Granted::Everything) { fault.to_string() } else { UNTOLD.to_owned() }
}

pub(crate) fn noted_afar(reach: &Granted, name: &str, note: &str) -> String {
    if matches!(reach, Granted::Everything) { format!("{name}: {note}") } else { format!("{name} {NOTED_AFAR}") }
}

pub(crate) fn told(reach: &Granted, answered: Result<Reply, Fault>) -> Result<Reply, Fault> {
    if matches!(reach, Granted::Everything) {
        return answered;
    }
    match answered {
        Ok(Reply::Collections(listed)) => Ok(Reply::Collections(listed.into_iter().map(described).collect())),
        Ok(Reply::Synced(reports)) => Ok(Reply::Synced(reports.into_iter().map(synced).collect())),
        Ok(reply) => Ok(reply),
        Err(Fault::Misasked(reason)) => Err(Fault::Misasked(reason)),
        Err(Fault::Refused(_) | Fault::Failed(_) | Fault::Unreachable(_)) => Err(Fault::Failed(UNTOLD.to_owned())),
    }
}

fn described(found: Described) -> Described {
    Described {
        name: found.name,
        source: String::new(),
        documents: found.documents,
        passages: found.passages,
        encoded: found.encoded,
        numberless: found.numberless,
        fields: found.fields,
        more_fields: found.more_fields,
        note: found.note,
        syncing: found.syncing,
        fault: found.fault.map(|fault| veiled(&fault)),
    }
}

fn veiled(fault: &str) -> String {
    let own = TOLD.into_iter().find(|told| fault.contains(told));
    own.unwrap_or(UNTOLD).to_owned()
}

fn paged(pages: PagesTold) -> PagesTold {
    let PagesTold { held, at_most, owed, entered, taken_up, .. } = pages;
    let reading = match pages.reading {
        PagesReading::Waiting(why) => PagesReading::Waiting(veiled(&why)),
        PagesReading::Recalled(why) => PagesReading::Recalled(veiled(&why)),
        PagesReading::Ended(why) => PagesReading::Ended(veiled(&why)),
        PagesReading::Underway { finished, pictures_wait } => {
            PagesReading::Underway { finished, pictures_wait: pictures_wait.as_deref().map(veiled) }
        }
        PagesReading::Idle | PagesReading::Unset => pages.reading,
    };
    let without_room = pages.without_room.map(|short| WithoutRoom { count: short.count, ..WithoutRoom::default() });
    let left = FilesLeft { count: pages.left.count, ..FilesLeft::default() };
    let lost_readings = NamedFiles { count: pages.lost_readings.count, ..NamedFiles::default() };
    PagesTold { held, at_most, owed, reading, entered, without_room, left, lost_readings, taken_up }
}

fn synced(report: Synced) -> Synced {
    Synced {
        name: report.name,
        phase: report.phase,
        added: report.added,
        changed: report.changed,
        removed: report.removed,
        unchanged: report.unchanged,
        skipped: report.skipped,
        skipped_files: Vec::new(),
        passages: report.passages,
        encoded: report.encoded,
        restarts: report.restarts,
        retaken: report.retaken,
        numberless: report.numberless,
        numberless_files: Vec::new(),
        failed: Vec::new(),
        failures: report.failures,
        lost: Vec::new(),
        losses: report.losses,
        dropped: report.dropped,
        dropped_fields: Vec::new(),
        long_files: Vec::new(),
        note: report.note.filter(|note| note == SYNCED_THERE),
        fault: report.fault.map(|fault| veiled(&fault)),
        pages: paged(report.pages),
        elapsed_ms: report.elapsed_ms,
    }
}
