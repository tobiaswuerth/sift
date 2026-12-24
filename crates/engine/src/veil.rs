use crate::access::Granted;
use crate::fault::Fault;
use crate::reply::{Described, PagesReading, PagesWaiting, Reply, Synced};

const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";
const IN_PART_AFAR: &str = "was searched in part where it is served: whoever runs that sift can see why";

pub(crate) fn said(reach: &Granted, fault: &Fault) -> String {
    match (reach, fault) {
        (Granted::Everything, _) | (Granted::Scoped { .. }, Fault::Misasked(_)) => fault.to_string(),
        (Granted::Scoped { .. }, Fault::Refused(_) | Fault::Failed(_) | Fault::Unreachable(_)) => UNTOLD.to_owned(),
    }
}

pub(crate) fn said_afar(reach: &Granted, fault: &Fault) -> String {
    if matches!(reach, Granted::Everything) { fault.to_string() } else { UNTOLD.to_owned() }
}

pub(crate) fn noted_afar(reach: &Granted, name: &str, note: &str) -> String {
    if matches!(reach, Granted::Everything) { format!("{name}: {note}") } else { format!("{name} {IN_PART_AFAR}") }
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
        fault: found.fault.map(|_| UNTOLD.to_owned()),
    }
}

fn waiting(pages: PagesWaiting) -> PagesWaiting {
    let ended = matches!(pages.reading, PagesReading::Ended(_));
    PagesWaiting { reading: if ended { PagesReading::Ended(UNTOLD.to_owned()) } else { pages.reading }, ..pages }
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
        numberless: report.numberless,
        numberless_files: Vec::new(),
        failed: Vec::new(),
        failures: report.failures,
        lost: Vec::new(),
        losses: report.losses,
        dropped: report.dropped,
        dropped_fields: Vec::new(),
        long_files: Vec::new(),
        note: None,
        fault: report.fault.map(|_| UNTOLD.to_owned()),
        pages: waiting(report.pages),
        elapsed_ms: report.elapsed_ms,
    }
}
