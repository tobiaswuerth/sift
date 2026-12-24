use std::path::Path;
use std::sync::Arc;

use sift_core::help::Helpers;
use sift_index::collection::Collection;
use sift_store::lock::Lock;

use crate::fault::Fault;
use crate::home::Home;

pub(crate) struct Local {
    pub(crate) collection: Arc<Collection>,
    _lock: Lock,
}

pub(crate) fn open(home: &Home, store: &Path, helpers: &Arc<dyn Helpers>) -> Result<Arc<Local>, Fault> {
    let lock = Lock::hold(store)?;
    let collection = Collection::open(Arc::clone(&home.files), Arc::clone(&home.clock), store, Arc::clone(helpers))?;
    Ok(Arc::new(Local { collection: Arc::new(collection), _lock: lock }))
}
