use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::Asker;
use sift_engine::call::Call;
use sift_engine::certificate::{PemFile, vouching};
use sift_engine::config::Remote;
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;
use sift_reach::exchange::PULSE_EVERY;
use sift_tls::trust::Trusted;

use crate::http::exchange::{Assurance, Post, Roots};
use crate::http::post::post;
use crate::http::secured::GREETING;

pub use crate::http::exchange::Nearness;

pub struct HttpFar {
    home: Home,
    dialer: Dialer,
    roots: Roots,
    near: Nearness,
    greeting: Duration,
    pulse: Duration,
}

impl HttpFar {
    #[must_use]
    pub fn new(home: &Home) -> Self {
        Self::reaching(home, IpAddr::is_loopback, GREETING, PULSE_EVERY)
    }

    #[must_use]
    pub fn reaching(home: &Home, near: Nearness, greeting: Duration, pulse: Duration) -> Self {
        let dialer = Dialer::timed(Arc::clone(&home.clock));
        Self { home: home.clone(), dialer, roots: Roots::default(), near, greeting, pulse }
    }

    pub fn trusted(&self, remote: &Remote) -> Result<Option<Trusted>, Fault> {
        let Some(file) = &remote.certificate else { return Ok(None) };
        let role = format!("the certificate named for {}", remote.address);
        vouching(&self.home, &PemFile { role: &role, file }).map(Some)
    }
}

impl Far for HttpFar {
    fn call(&self, remote: &Remote, call: &Call, wait: CallWait, asker: &Asker) -> Result<Reply, Fault> {
        let named = self.trusted(remote)?;
        let platform = Assurance::Platform { roots: &self.roots, near: self.near };
        let trust = named.as_ref().map_or(platform, Assurance::Named);
        let (address, token) = (&remote.address, remote.token.as_str());
        let request = Post { address, token, call, trust, greeting: self.greeting, pulse: self.pulse, asker };
        Ok(post(&self.dialer, &request, wait)?)
    }
}
