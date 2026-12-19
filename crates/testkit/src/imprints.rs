use std::path::Path;

use sift_store::container::{Container, Imprint};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Layered, catalog_name};

pub fn imprint(io: Io<'_>, path: &Path) -> Result<Imprint, Failure> {
    Ok(Container::open(io, path)?.imprint())
}

pub fn layers(io: Io<'_>, folder: &Path, ids: &[u64]) -> Result<Vec<Layered>, Failure> {
    ids.iter().map(|id| Ok(Layered { id: *id, imprint: imprint(io, &folder.join(catalog_name(*id)))? })).collect()
}
