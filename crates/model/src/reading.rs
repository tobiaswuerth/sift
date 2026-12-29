use std::path::Path;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

const PIECE: u64 = 32 << 20;

pub(crate) fn within(
    files: &dyn Files,
    path: &Path,
    most: u64,
    deadline: Deadline,
) -> Result<Option<Vec<u8>>, Failure> {
    let length = files.length(path)?;
    if length > most { Ok(None) } else { exact(files, path, 0, length, deadline).map(Some) }
}

pub(crate) fn exact(
    files: &dyn Files,
    path: &Path,
    from: u64,
    length: u64,
    deadline: Deadline,
) -> Result<Vec<u8>, Failure> {
    let bytes = files.read(path, from, length, deadline)?;
    if wide(bytes.len()) == length { Ok(bytes) } else { Err(Failure::Damaged(path.to_owned())) }
}

pub(crate) type Pace<'a> = dyn Fn() -> Deadline + 'a;

pub(crate) fn hashed(files: &dyn Files, path: &Path, deadline: Deadline) -> Result<ContentHash, Failure> {
    hashed_at(files, path, &|| deadline)
}

pub(crate) fn hashed_at(files: &dyn Files, path: &Path, pace: &Pace<'_>) -> Result<ContentHash, Failure> {
    let length = files.length(path)?;
    let mut hashing = Hashing::default();
    let mut from = 0_u64;
    while from < length {
        let piece = exact(files, path, from, PIECE.min(length.saturating_sub(from)), pace())?;
        hashing.add(&piece);
        from = from.saturating_add(PIECE);
    }
    Ok(hashing.done())
}
