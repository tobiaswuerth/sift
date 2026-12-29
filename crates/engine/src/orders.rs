use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_encode::Encoder;
use sift_sched::pool::Pool;
use sift_sync::LeftOutPassages;

use crate::config::ModelChoice;
use crate::fault::Fault;
use crate::job::Order;
use crate::lending::{Lender, LentFrom, LentModel, Unlent};
use crate::local::Local;
use crate::models::PagesRead;
use crate::reading::ReadingOrder;
use crate::setup::Setup;

const ENCODER_OF_NOTHING: &str = "its collection was removed: this sync encodes no further";
const READER_OF_NOTHING: &str = "the collection was removed: its pages are read no further";

struct KeptModel<'a, M: ?Sized> {
    held: Option<&'a Result<Arc<M>, Fault>>,
    chosen: &'a ModelChoice,
    once_removed: &'static str,
}

fn encoder(setup: &Setup, name: &str) -> Result<LentModel<dyn Encoder>, Unlent> {
    let held = setup.models.encoders.as_ref();
    kept_model(setup, name, &KeptModel { held, chosen: &setup.config.model, once_removed: ENCODER_OF_NOTHING })
}

fn reader(setup: &Setup, name: &str) -> Result<LentModel<PagesRead>, Unlent> {
    let held = setup.models.readers.as_ref();
    kept_model(setup, name, &KeptModel { held, chosen: &setup.config.reader, once_removed: READER_OF_NOTHING })
}

fn kept_model<M: ?Sized>(setup: &Setup, name: &str, kept: &KeptModel<'_, M>) -> Result<LentModel<M>, Unlent> {
    let KeptModel { held, chosen, once_removed } = *kept;
    if !setup.local.contains_key(name) {
        return Err(Unlent::Unfit(once_removed.to_owned()));
    }
    match held {
        None => Err(Unlent::Unset),
        Some(Ok(model)) => Ok(LentModel { model: Arc::clone(model), from: LentFrom::of(&setup.config, chosen) }),
        Some(Err(why)) => Err(Unlent::Unfit(why.to_string())),
    }
}

pub(crate) struct Orders {
    pub(crate) live: Arc<Mutex<Arc<Setup>>>,
    pub(crate) pool: Arc<Pool>,
}

impl Orders {
    pub(crate) fn order(&self, setup: &Setup, name: &str, local: &Arc<Local>) -> Order {
        let live = || (Arc::clone(&self.live), name.to_owned());
        let ((meant, own), (read, paged)) = (live(), live());
        let encoders: Lender<dyn Encoder> = Arc::new(move || encoder(&locked(&meant), &own));
        let readers: Lender<PagesRead> = Arc::new(move || reader(&locked(&read), &paged));
        let reading = || ReadingOrder { lender: readers, drawers: setup.drawers.clone() };
        Order {
            name: name.to_owned(),
            local: Arc::clone(local),
            folder: setup.folder(name),
            dimensions: setup.config.dimensions.get(name).copied(),
            left_out: LeftOutPassages::Stay,
            pool: Arc::clone(&self.pool),
            encoders: setup.models.encoders.as_ref().map(|_| encoders),
            readers: setup.models.readers.as_ref().map(|_| reading()),
            converter: setup.converter(),
        }
    }
}
