use std::sync::Arc;

use crate::report::RecallCause;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalledBack {
    pub cause: RecallCause,
    pub said: String,
}

pub type Recall = dyn Fn() -> Option<CalledBack> + Send + Sync;
pub type ReadingRecall = dyn Fn() -> Option<RecallCause> + Send + Sync;

#[must_use]
pub fn never<T: 'static>() -> Arc<dyn Fn() -> Option<T> + Send + Sync> {
    Arc::new(|| None)
}

pub struct Lent<M: ?Sized> {
    pub model: Arc<M>,
    pub recall: Arc<Recall>,
}

impl<M: ?Sized> Clone for Lent<M> {
    fn clone(&self) -> Self {
        Self { model: Arc::clone(&self.model), recall: Arc::clone(&self.recall) }
    }
}

impl<M: ?Sized> Lent<M> {
    #[must_use]
    pub fn kept(model: Arc<M>) -> Self {
        Self { model, recall: never() }
    }

    #[must_use]
    pub fn recalled(&self) -> Option<CalledBack> {
        (self.recall)()
    }
}
