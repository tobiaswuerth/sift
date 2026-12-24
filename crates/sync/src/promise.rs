use std::fmt;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_encode::Running;

const LOAN_NAP: Duration = Duration::from_millis(20);
const RENEWAL_LOOK: Duration = Duration::from_millis(20);
const UNRENEWED: &str = "the model failed and was not started anew";
const ANOTHER: &str = "what came in its place is broken too, or another model";

pub enum Lent<M: ?Sized> {
    Ready(Arc<M>),
    Loading,
    Failed(String),
}

pub trait Promised<M: ?Sized>: Send + Sync {
    fn lent(&self, patience: Duration) -> Lent<M>;

    fn recalled(&self) -> Option<String> {
        None
    }
}

#[derive(Debug)]
pub(crate) enum Unrenewed {
    Failed(String),
    Another,
}

impl fmt::Display for Unrenewed {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(why) => write!(shown, "{UNRENEWED}: {why}"),
            Self::Another => write!(shown, "{UNRENEWED}: {ANOTHER}"),
        }
    }
}

pub(crate) struct Loan<M: ?Sized> {
    promised: Arc<dyn Promised<M>>,
    held: Mutex<Option<Arc<M>>>,
    changed: Condvar,
}

impl<M: Running + ?Sized> Loan<M> {
    pub(crate) fn of(promised: &Arc<dyn Promised<M>>) -> Self {
        Self { promised: Arc::clone(promised), held: Mutex::default(), changed: Condvar::new() }
    }

    pub(crate) fn asked(&self, patience: Duration) -> Lent<M> {
        self.promised.lent(patience)
    }

    pub(crate) fn recalled(&self) -> Option<String> {
        self.promised.recalled()
    }

    pub(crate) fn keep(&self, model: &Arc<M>) {
        *locked(&self.held) = Some(Arc::clone(model));
        self.changed.notify_all();
    }

    pub(crate) fn held(&self) -> Option<Arc<M>> {
        locked(&self.held).clone()
    }

    pub(crate) fn napped(&self) -> Option<Arc<M>> {
        awaited(&self.changed, locked(&self.held), LOAN_NAP, |held| held.is_none()).clone()
    }

    pub(crate) fn renewed(&self, broken: &M, stopped: &dyn Fn() -> bool) -> Result<Option<Arc<M>>, Unrenewed> {
        let before = broken.model().weights;
        while !stopped() {
            match self.asked(RENEWAL_LOOK) {
                Lent::Loading => {}
                Lent::Failed(why) => return Err(Unrenewed::Failed(why)),
                Lent::Ready(fresh) if fresh.broken().is_some() || fresh.model().weights != before => {
                    return Err(Unrenewed::Another);
                }
                Lent::Ready(fresh) => return Ok(Some(fresh)),
            }
        }
        Ok(None)
    }
}
