use sift_search::answer::{LACKING, LATE, READ_LATE, UNMEANT_IN_TIME, UNRANKED_IN_TIME};

use crate::access::Granted;
use crate::fault::Fault;
use crate::reply::{Described, PagesReading, PagesWaiting, Reply, STOPPED_READING, STOPPED_SYNC, SYNCED_THERE, Synced};

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const UNOPENED: &str = "its store could not be opened: `sift status` says why and what to do";
const NOTED_AFAR: &str = "was answered with a note where it is served: whoever runs that sift can see it";

const TOLD: [&str; 3] = [LACKING, STOPPED_SYNC, STOPPED_READING];
const LATENESS: [&str; 3] = [LATE, UNMEANT_IN_TIME, UNRANKED_IN_TIME];

pub(crate) fn said(reach: &Granted, fault: &Fault) -> String {
    match (reach, fault) {
        (Granted::Everything, _) | (Granted::Scoped { .. }, Fault::Misasked(_)) => fault.to_string(),
        (Granted::Scoped { .. }, Fault::Refused(reason) | Fault::Failed(reason) | Fault::Unreachable(reason)) => {
            (if reason == READ_LATE { READ_LATE } else { UNTOLD }).to_owned()
        }
    }
}

pub(crate) fn unopened() -> Fault {
    Fault::Failed(UNOPENED.to_owned())
}

pub(crate) fn said_afar(reach: &Granted, fault: &Fault) -> String {
    if matches!(reach, Granted::Everything) { fault.to_string() } else { UNTOLD.to_owned() }
}

pub(crate) fn noted_afar(reach: &Granted, name: &str, note: &str) -> String {
    if matches!(reach, Granted::Everything) {
        return format!("{name}: {note}");
    }
    let late = LATENESS.iter().filter(|told| note.contains(**told)).map(|told| format!("{name}: {told}"));
    let other = note.split("; ").any(|said| !LATENESS.contains(&said));
    late.chain(other.then(|| format!("{name} {NOTED_AFAR}"))).collect::<Vec<String>>().join("; ")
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

fn waiting(pages: PagesWaiting) -> PagesWaiting {
    let reading =
        if let PagesReading::Ended(why) = &pages.reading { PagesReading::Ended(veiled(why)) } else { pages.reading };
    PagesWaiting { reading, ..pages }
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
        pages: waiting(report.pages),
        elapsed_ms: report.elapsed_ms,
    }
}
