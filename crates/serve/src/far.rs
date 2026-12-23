use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::certificate::{PemFile, pem, unfit};
use sift_engine::config::Remote;
use sift_engine::far::Far;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;
use sift_tls::trust::Trusted;

use crate::http::exchange::{Assurance, Post};
use crate::http::post::post;
use crate::http::secured::Roots;
use crate::wire::{replies, requests};

pub use crate::http::exchange::Nearness;

pub struct HttpFar {
    home: Home,
    dialer: Dialer,
    roots: Roots,
    near: Nearness,
}

impl HttpFar {
    #[must_use]
    pub fn new(home: &Home) -> Self {
        Self::reaching(home, IpAddr::is_loopback)
    }

    #[must_use]
    pub fn reaching(home: &Home, near: Nearness) -> Self {
        let dialer = Dialer::timed(Arc::clone(&home.clock));
        Self { home: home.clone(), dialer, roots: Roots::default(), near }
    }

    pub fn trusted(&self, remote: &Remote) -> Result<Option<Trusted>, Fault> {
        let Some(file) = &remote.certificate else { return Ok(None) };
        let role = format!("the certificate named for {}", remote.address);
        let bytes = pem(&self.home, &PemFile { role: &role, file })?;
        Trusted::read(&bytes, file).map(Some).map_err(|mistrust| unfit(&role, &mistrust))
    }
}

impl Far for HttpFar {
    fn call(&self, remote: &Remote, call: &Call, patience: Duration) -> Result<Reply, Fault> {
        let (path, body) = (format!("/v1/{}", call.name()), requests::encoded(call));
        let named = self.trusted(remote)?;
        let platform = Assurance::Platform { roots: &self.roots, near: self.near };
        let trust = named.as_ref().map_or(platform, Assurance::Named);
        let request = Post { address: &remote.address, path: &path, token: remote.token.as_str(), body: &body, trust };
        let received = post(&self.dialer, &request, patience).map_err(Fault::from)?;
        replies::settled(call, received.status, &received.body)
    }
}
