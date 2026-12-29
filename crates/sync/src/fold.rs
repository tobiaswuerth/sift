use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::manifest::Segment;

use crate::disk_ledger::with_margin;
use crate::report::Shortfall;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fold {
    Merge(Vec<u64>),
    Join { segment: u64, files: Vec<u64> },
}

impl Fold {
    #[must_use]
    pub fn segments(&self) -> &[u64] {
        match self {
            Self::Merge(ids) => ids,
            Self::Join { segment, .. } => std::slice::from_ref(segment),
        }
    }
}

pub(crate) fn needed(snapshot: &Snapshot, folds: &[Fold]) -> u64 {
    folds.iter().map(|fold| needed_by(snapshot, fold)).fold(0, u64::saturating_add)
}

pub(crate) fn room(
    collection: &Collection,
    snapshot: &Snapshot,
    folds: &[Fold],
    promised: u64,
) -> Result<Option<Shortfall>, Failure> {
    let free = collection.working().files.free(collection.folder())?.saturating_sub(promised);
    let needed = needed(snapshot, folds);
    Ok((free <= needed).then_some(Shortfall { free, needed }))
}

fn needed_by(snapshot: &Snapshot, fold: &Fold) -> u64 {
    let Rewritten { files, vectors } = rewritten(snapshot, fold);
    with_margin(files).saturating_add(vectors)
}

#[derive(Default)]
struct Rewritten {
    files: u64,
    vectors: u64,
}

fn vectors(segment: &Segment, chosen: Option<&[u64]>) -> u64 {
    let parts = segment.parts.iter().filter(|part| chosen.is_none_or(|files| files.contains(&part.id)));
    parts.map(|part| part.imprint.length).fold(0_u64, u64::saturating_add)
}

fn rewritten(snapshot: &Snapshot, fold: &Fold) -> Rewritten {
    let segments = &snapshot.manifest().segments;
    match fold {
        Fold::Merge(ids) => {
            segments.iter().filter(|segment| ids.contains(&segment.id)).fold(Rewritten::default(), |sum, segment| {
                let carried = vectors(segment, None);
                let whole = segment.text.length.saturating_add(segment.lex.length).saturating_add(carried);
                Rewritten { files: sum.files.saturating_add(whole), vectors: sum.vectors.saturating_add(carried) }
            })
        }
        Fold::Join { segment, files } => {
            let joined = segments.iter().filter(|held| held.id == *segment).map(|held| vectors(held, Some(files)));
            let carried = joined.fold(0_u64, u64::saturating_add);
            Rewritten { files: carried, vectors: carried }
        }
    }
}
