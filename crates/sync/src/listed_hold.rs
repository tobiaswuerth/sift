use sift_convert::ConverterKind;
use sift_core::hash::ContentHash;
use sift_store::catalog::Entry;

use crate::claims::Claimed;
use crate::holding::queue_hold;
use crate::run::{Run, checked, path_held};
use crate::trials::conversion;
use crate::work::Fetch;

pub(crate) enum HoldMet {
    NoHold,
    Stands,
    Enters(Entry),
    Ends,
}

pub(crate) fn hold_met(run: &Run, fetch: &Fetch) -> HoldMet {
    let Some(held) = path_held(run, &fetch.path) else { return HoldMet::NoHold };
    run.held_paths.note_listing(&held);
    let kind = fetch.target.kind().filter(|kind| !kind.nests && held.stamp == fetch.stamp);
    let content = held.content;
    let (Some(reading), Some(kind)) = (&run.reading, kind.filter(|kind| converted_by(run, &content, kind))) else {
        return HoldMet::Ends;
    };
    if !run.claim(&content, Some(kind)) && run.claims.of(&content) == Claimed::Never {
        return HoldMet::Enters(held.entry());
    }
    queue_hold(run, reading, &held);
    HoldMet::Stands
}

fn converted_by(run: &Run, content: &ContentHash, kind: &ConverterKind) -> bool {
    let document = run.collection.snapshot().holds().document(run.collection.working(), content);
    checked(run, document, None).is_some_and(|document| document.converter == conversion(kind))
}

pub(crate) fn meet(run: &Run, path: &str) {
    if let Some(held) = path_held(run, path) {
        run.held_paths.note_listing(&held);
    }
}
