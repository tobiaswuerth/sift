use sift_engine::reply::{Documents, Missed};
use sift_search::answer::{Lines, NEWER_HELD, VersionShown};

use crate::wire::bodies::{DocumentsBody, LinesBody, UnreadBody, fielded, unfielded};

pub(crate) fn newer(version: VersionShown) -> Option<String> {
    (version == VersionShown::NewerHeld).then(|| NEWER_HELD.to_owned())
}

pub(crate) const fn version(newer: Option<&String>) -> VersionShown {
    if newer.is_some() { VersionShown::NewerHeld } else { VersionShown::Newest }
}

pub(crate) fn read(documents: &Documents) -> DocumentsBody {
    let lines = |lines: &Lines| LinesBody {
        at: lines.at.clone(),
        text: lines.text.clone(),
        rest: lines.rest.clone(),
        note: lines.note.clone(),
        fields: fielded(&lines.fields),
        newer: newer(lines.version),
    };
    let unread =
        documents.failed.iter().map(|each| UnreadBody { pointer: each.pointer.clone(), reason: each.reason.clone() });
    DocumentsBody {
        documents: documents.read.iter().map(lines).collect(),
        omitted: documents.left_out.clone(),
        failed: unread.collect(),
    }
}

pub(crate) fn documents(body: DocumentsBody) -> Documents {
    let lines = |own: LinesBody| {
        let fields = unfielded(&own.fields);
        Lines {
            at: own.at,
            text: own.text,
            rest: own.rest,
            note: own.note,
            fields,
            version: version(own.newer.as_ref()),
        }
    };
    Documents {
        read: body.documents.into_iter().map(lines).collect(),
        left_out: body.omitted,
        failed: body.failed.into_iter().map(|each| Missed { pointer: each.pointer, reason: each.reason }).collect(),
    }
}
