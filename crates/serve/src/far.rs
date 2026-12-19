use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Call;
use sift_engine::config::Remote;
use sift_engine::far::Far;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

use crate::http::{Post, post};
use crate::wire::{replies, requests};

pub struct HttpFar {
    clock: Arc<dyn Clock>,
}

impl HttpFar {
    #[must_use]
    pub const fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl Far for HttpFar {
    fn call(&self, remote: &Remote, call: &Call, patience: Duration) -> Result<Reply, Fault> {
        let (path, body) = (format!("/v1/{}", call.name()), requests::encoded(call)?);
        let request = Post { address: &remote.address, path: &path, token: &remote.token, body: &body };
        let received = post(&request, patience, self.clock.as_ref()).map_err(Fault::from)?;
        replies::settled(call, received.status, &received.body)
    }
}
