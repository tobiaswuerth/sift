use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::config::Remote;
use sift_engine::far::Far;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

use crate::http::exchange::Post;
use crate::http::post::post;
use crate::wire::{replies, requests};

#[derive(Default)]
pub struct HttpFar;

impl Far for HttpFar {
    fn call(&self, remote: &Remote, call: &Call, patience: Duration) -> Result<Reply, Fault> {
        let (path, body) = (format!("/v1/{}", call.name()), requests::encoded(call));
        let request = Post { address: &remote.address, path: &path, token: remote.token.as_str(), body: &body };
        let received = post(&request, patience).map_err(Fault::from)?;
        replies::settled(call, received.status, &received.body)
    }
}
