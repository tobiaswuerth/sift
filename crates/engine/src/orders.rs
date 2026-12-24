use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;

use crate::jobs::Order;
use crate::lending::Lender;
use crate::setup::Setup;

pub(crate) struct Orders {
    pub(crate) live: Arc<Mutex<Arc<Setup>>>,
    pub(crate) pool: Arc<Pool>,
}

impl Orders {
    pub(crate) fn order(&self, setup: &Setup, name: &str, collection: &Arc<Collection>) -> Order {
        let (live, lent) = (Arc::clone(&self.live), name.to_owned());
        let lender: Lender<dyn Encoder> = Arc::new(move || locked(&live).lending(&lent));
        Order {
            name: name.to_owned(),
            collection: Arc::clone(collection),
            folder: setup.folder(name),
            dimensions: setup.config.dimensions.get(name).copied(),
            pool: Arc::clone(&self.pool),
            encoders: setup.models.encoders.as_ref().map(|_| lender),
            converter: setup.converter(),
        }
    }
}
