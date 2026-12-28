use std::sync::Arc;

pub type Recall = dyn Fn() -> Option<String> + Send + Sync;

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
        Self { model, recall: Arc::new(|| None) }
    }

    #[must_use]
    pub fn recalled(&self) -> Option<String> {
        (self.recall)()
    }
}
