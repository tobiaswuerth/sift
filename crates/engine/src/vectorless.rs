use sift_index::snapshot::{Snapshot, vectorless};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_sync::numberless::NO_VECTOR;
use sift_sync::report::Skipped;

use crate::reply::{MOST_WITHOUT_VECTOR_NAMED, WithoutVector};

pub(crate) fn without_vector(snapshot: &Snapshot, io: Io<'_>) -> WithoutVector {
    let mut found = WithoutVector::default();
    found.fault = name_holders(&mut found, snapshot, io).err().map(|failure| failure.to_string());
    found
}

fn name_holders(found: &mut WithoutVector, snapshot: &Snapshot, io: Io<'_>) -> Result<(), Failure> {
    let mut before = None;
    let rows = snapshot.parts().iter().flat_map(|part| vectorless(part).map(move |row| (part, row)));
    for (part, row) in rows {
        let left = MOST_WITHOUT_VECTOR_NAMED.saturating_sub(found.named.len());
        if left == 0 {
            return Ok(());
        }
        let Some(document) = part.opened.document(io, row)? else { continue };
        if before.replace(document) == Some(document) {
            continue;
        }
        let holders = snapshot.catalog().holders(io, &document, left)?;
        found.named.extend(holders.into_iter().map(|path| Skipped { path, reason: NO_VECTOR.to_owned() }));
    }
    Ok(())
}
