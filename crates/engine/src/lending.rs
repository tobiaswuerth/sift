use std::sync::Arc;

use sift_sync::lent::Lent;

use crate::fault::Fault;

pub(crate) const YIELDED: &str = "another sync was asked for: it encodes what is left";
const REPLACED: &str = "another model was set: sync again to encode with it";

pub(crate) enum Lending<M: ?Sized> {
    Model(Arc<M>),
    Gone(String),
}

pub(crate) type Lender<M> = Arc<dyn Fn() -> Lending<M> + Send + Sync>;

pub(crate) trait Borrower: Send + Sync {
    fn overtaken(&self) -> bool;
}

pub(crate) fn lent<M: ?Sized + Send + Sync + 'static>(
    lender: Lender<M>,
    borrower: Box<dyn Borrower>,
) -> Result<Lent<M>, Fault> {
    let model = match lender() {
        Lending::Model(model) => model,
        Lending::Gone(why) => return Err(Fault::Refused(why)),
    };
    let held = Arc::clone(&model);
    let recall = move || match lender() {
        Lending::Gone(why) => Some(why),
        Lending::Model(now) if !Arc::ptr_eq(&now, &held) => Some(REPLACED.to_owned()),
        Lending::Model(_) => borrower.overtaken().then(|| YIELDED.to_owned()),
    };
    Ok(Lent { model, recall: Arc::new(recall) })
}
