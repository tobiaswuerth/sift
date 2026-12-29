use std::path::Path;
use std::sync::Arc;

use sift_core::help::Helpers;
use sift_index::collection::Collection;
use sift_store::lock::Lock;

use crate::fault::Fault;
use crate::home::Home;
use crate::store_changes::{FilesCounted, StoreChanges};

pub(crate) struct Local {
    pub(crate) collection: Arc<Collection>,
    pub(crate) changes: StoreChanges,
    _lock: Lock,
}

pub(crate) fn open(home: &Home, store: &Path, helpers: &Arc<dyn Helpers>) -> Result<Arc<Local>, Fault> {
    let lock = Lock::hold(store)?;
    let changes = StoreChanges::default();
    let files = Arc::new(FilesCounted { files: Arc::clone(&home.files), changes: changes.clone() });
    let collection = Collection::open(files, Arc::clone(&home.clock), store, Arc::clone(helpers))?;
    Ok(Arc::new(Local { collection: Arc::new(collection), changes, _lock: lock }))
}
