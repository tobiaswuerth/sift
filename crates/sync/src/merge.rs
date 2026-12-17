use std::sync::Arc;

use sift_index::collection::Collection;
use sift_index::merge::merged;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Segment, lex_name, text_name, vector_name};

const FAN: usize = 8;
// A merge builds its files in memory, so a segment of a million rows is final.
const FINAL: u32 = 1 << 20;
const DEAD_SHARE: u32 = 5;

/// Folds segments until none is due: eight of one size tier become one, and a segment whose dead rows pass a fifth
/// of it is written again without them. Returns how many segments were folded.
pub fn merges(collection: &Arc<Collection>) -> Result<u64, Failure> {
    let mut folded = 0;
    loop {
        let snapshot = collection.snapshot();
        let Some(group) = due(&snapshot) else { break };
        let parts: Vec<&Part> = group.iter().filter_map(|number| snapshot.parts().get(*number)).collect();
        let built = merged(collection.patient(), &parts)?;
        let id = collection.fresh();
        collection.place(&text_name(id), &built.text)?;
        collection.place(&lex_name(id), &built.lex)?;
        let mut segment = Segment { id, rows: built.rows, ..Segment::default() };
        if let Some(vectors) = &built.vectors {
            let part = collection.fresh();
            collection.place(&vector_name(id, part), vectors)?;
            segment.parts.push(Attached { id: part, first: 0, rows: built.rows });
        }
        let ids: Vec<u64> = parts.iter().map(|part| part.opened.id).collect();
        let mut manifest = snapshot.manifest().clone();
        let place = manifest.segments.iter().position(|held| ids.contains(&held.id)).unwrap_or_default();
        manifest.segments.retain(|held| !ids.contains(&held.id));
        manifest.segments.insert(place.min(manifest.segments.len()), segment);
        collection.publish(manifest)?;
        folded += u64::try_from(group.len()).unwrap_or(u64::MAX);
    }
    Ok(folded)
}

fn due(snapshot: &Snapshot) -> Option<Vec<usize>> {
    let parts = snapshot.parts();
    let live = |part: &Part| part.opened.lexicon.rows() - part.dead.count();
    let wasteful =
        parts.iter().position(|part| kind(part).is_some() && part.dead.count() * DEAD_SHARE > part.dead.rows());
    if let Some(number) = wasteful {
        return Some(vec![number]);
    }
    let open: Vec<(usize, (u32, bool))> = parts
        .iter()
        .enumerate()
        .filter(|(_, part)| live(part) < FINAL)
        .filter_map(|(number, part)| Some((number, (live(part).bit_width() / 3, kind(part)?))))
        .collect();
    open.iter().find_map(|(_, wanted)| {
        let alike: Vec<usize> = open.iter().filter(|(_, class)| class == wanted).map(|(number, _)| *number).collect();
        (alike.len() >= FAN).then(|| alike.into_iter().take(FAN).collect())
    })
}

/// Whether every row of a segment is encoded (`true`) or none is (`false`); a segment partly encoded is not merged,
/// and segments of the two kinds are never merged together, so that no vector is lost.
fn kind(part: &Part) -> Option<bool> {
    if part.vectors.is_empty() {
        return Some(false);
    }
    (covered(&part.vectors) == part.opened.lexicon.rows()).then_some(true)
}
