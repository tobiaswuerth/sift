use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::Running;
use sift_sync::promise::{Lent, Promised};

use crate::model::ModelSlot;

pub(crate) const OVERTAKEN: &str = "another sync was asked for before the model was ready: that sync encodes";
pub(crate) const YIELDED: &str = "another sync was asked for: it encodes what is left";
const REPLACED: &str = "another model was set: sync again to encode with it";
const YIELD_LOOK: Duration = Duration::from_millis(50);

pub(crate) enum Lending<M: ?Sized> {
    Slot(Arc<ModelSlot<M>>),
    Gone(&'static str),
}

pub(crate) type Lender<M> = Arc<dyn Fn() -> Lending<M> + Send + Sync>;

pub(crate) trait Borrower: Send + Sync {
    fn overtaken(&self) -> bool;

    fn hear_note(&self, _note: Option<String>) {}
}

pub(crate) struct Borrowed<M: ?Sized> {
    lender: Lender<M>,
    borrower: Box<dyn Borrower>,
    lent: Mutex<Option<Arc<ModelSlot<M>>>>,
}

impl<M: ?Sized> Borrowed<M> {
    pub(crate) fn from(lender: Lender<M>, borrower: Box<dyn Borrower>) -> Self {
        Self { lender, borrower, lent: Mutex::new(None) }
    }

    fn replaced(&self, slot: &Arc<ModelSlot<M>>) -> bool {
        locked(&self.lent).as_ref().is_some_and(|lent| !Arc::ptr_eq(lent, slot))
    }
}

impl<M: Running + ?Sized + 'static> Promised<M> for Borrowed<M> {
    fn lent(&self, patience: Duration) -> Lent<M> {
        let slot = match (self.lender)() {
            Lending::Slot(slot) => slot,
            Lending::Gone(why) => return Lent::Failed(why.to_owned()),
        };
        let overtaken = self.borrower.overtaken();
        match slot.awaited(if overtaken { Duration::ZERO } else { patience.min(YIELD_LOOK) }) {
            Some(Ok(model)) => {
                self.borrower.hear_note(slot.status().note().map(str::to_owned));
                *locked(&self.lent) = Some(slot);
                Lent::Ready(model)
            }
            Some(Err(fault)) => Lent::Failed(fault.to_string()),
            None if overtaken => Lent::Failed(OVERTAKEN.to_owned()),
            None => Lent::Loading,
        }
    }

    fn recalled(&self) -> Option<String> {
        let why = match (self.lender)() {
            Lending::Gone(why) => Some(why),
            Lending::Slot(slot) if self.replaced(&slot) => Some(REPLACED),
            Lending::Slot(_) => self.borrower.overtaken().then_some(YIELDED),
        };
        why.map(str::to_owned)
    }
}
