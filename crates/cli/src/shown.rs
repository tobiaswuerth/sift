use std::time::Duration;

use serde_json::{Value, json};
use sift_index::snapshot::Snapshot;
use sift_search::answer::{Answer, Lines};
use sift_sync::Report;

fn millis(span: Duration) -> f64 {
    (span.as_secs_f64() * 10_000.0).round() / 10.0
}

pub(crate) fn report(report: &Report) -> String {
    let worked: Duration = report.stages.iter().map(|stage| stage.tally.work).sum();
    let stages: Vec<Value> = report
        .stages
        .iter()
        .map(|stage| {
            json!({
                "stage": stage.name,
                "units": stage.tally.units,
                "work_ms": millis(stage.tally.work),
                "busy_ms": millis(stage.tally.busy),
                "ready_ms": millis(stage.tally.ready),
                "starved_ms": millis(stage.tally.starved),
                "blocked_ms": millis(stage.tally.blocked),
            })
        })
        .collect();
    let failed: Vec<Value> =
        report.failed.iter().map(|(path, reason)| json!({ "path": path, "reason": reason })).collect();
    let shown = json!({
        "added": report.added,
        "changed": report.changed,
        "removed": report.removed,
        "unchanged": report.unchanged,
        "skipped": report.skipped,
        "passages": report.passages,
        "failed": failed,
        "elapsed_ms": millis(report.elapsed),
        "threads_busy": (worked.as_secs_f64() / report.elapsed.as_secs_f64().max(1e-9) * 100.0).round() / 100.0,
        "stages": stages,
    });
    format!("{shown:#}")
}

pub(crate) fn answer(answer: &Answer) -> String {
    let hits: Vec<Value> = answer
        .hits
        .iter()
        .map(|hit| json!({ "at": hit.at, "under": hit.under, "text": hit.text, "copies": hit.copies }))
        .collect();
    let steps: Vec<Value> =
        answer.steps.iter().map(|(step, took)| json!({ "step": step, "ms": millis(*took) })).collect();
    let shown = json!({
        "partial": answer.partial,
        "hits": hits,
        "omitted": { "size": answer.left_out, "more": answer.more },
        "steps": steps,
    });
    format!("{shown:#}")
}

pub(crate) fn lines(lines: &Lines) -> String {
    let shown = json!({ "at": lines.at, "text": lines.text, "rest": lines.rest });
    format!("{shown:#}")
}

pub(crate) fn status(snapshot: &Snapshot) -> String {
    let documents = snapshot.catalog().iter().filter(|entry| entry.state.content().is_some()).count();
    let rows: u64 = snapshot.parts().iter().map(|part| u64::from(part.dead.rows())).sum();
    let dead: u64 = snapshot.parts().iter().map(|part| u64::from(part.dead.count())).sum();
    let shown = json!({
        "source": snapshot.manifest().source,
        "manifest": snapshot.manifest().number,
        "documents": documents,
        "segments": snapshot.parts().len(),
        "passages": rows - dead,
        "dead_passages": dead,
    });
    format!("{shown:#}")
}
