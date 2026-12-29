use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hyper::StatusCode;
use sift_core::held::locked;
use sift_engine::access::Granted;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::Trusted;

pub(crate) const CALL_PATH: &str = "/v1/";
pub(crate) const STOP_PATH: &str = "/v1/stop";
pub(crate) const MOST_BODY: usize = 1 << 20;
pub(crate) const JSON: &str = "application/json";
pub(crate) const DOOR_SIGN: &str = "sift";
pub(crate) const MISSING_TOKEN: &str = "the token is missing or wrong: send Authorization: Bearer TOKEN";
pub(crate) const UNCHECKED_TOKEN: &str =
    "tokens cannot be checked here just now: try again later, or tell whoever runs this sift";

pub(crate) struct Inbound {
    pub(crate) path: String,
    pub(crate) body: Vec<u8>,
    pub(crate) reach: Granted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HttpStatus {
    Ok,
    BadRequest,
    Unauthorized,
    NotFound,
    MethodNotAllowed,
    Failed,
    Unavailable,
}

impl HttpStatus {
    pub(crate) const fn code(self) -> StatusCode {
        match self {
            Self::Ok => StatusCode::OK,
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::Failed => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

pub(crate) struct Answered {
    pub(crate) status: HttpStatus,
    pub(crate) body: Vec<u8>,
}

pub(crate) type Handler = Arc<dyn Fn(&Inbound) -> Answered + Send + Sync>;
pub(crate) type Verifier = Arc<dyn Fn(&str) -> Result<Granted, Answered> + Send + Sync>;

#[derive(Debug)]
pub(crate) enum Posted {
    Unreachable(String),
    Gone(String),
    Foreign(String),
    Settled(Fault),
}

impl From<Posted> for Fault {
    fn from(posted: Posted) -> Self {
        match posted {
            Posted::Unreachable(reason) | Posted::Gone(reason) => Self::Unreachable(reason),
            Posted::Foreign(reason) => Self::Failed(reason),
            Posted::Settled(fault) => fault,
        }
    }
}

#[derive(Default)]
pub(crate) struct Roots {
    held: Mutex<Option<Trusted>>,
}

impl Roots {
    pub(crate) fn trusted(&self) -> Result<Trusted, Mistrust> {
        let mut held = locked(&self.held);
        if let Some(trusted) = held.as_ref() {
            return Ok(trusted.clone());
        }
        let fresh = Trusted::platform()?;
        *held = Some(fresh.clone());
        Ok(fresh)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Assurance<'a> {
    Signed,
    Named(&'a Trusted),
    Platform { roots: &'a Roots, near: Nearness },
}

pub type Nearness = fn(&IpAddr) -> bool;

pub(crate) struct Post<'a> {
    pub(crate) address: &'a str,
    pub(crate) token: &'a str,
    pub(crate) call: &'a Call,
    pub(crate) trust: Assurance<'a>,
    pub(crate) greeting: Duration,
    pub(crate) pulse: Duration,
}

pub(crate) fn refused(status: HttpStatus, reason: &str) -> Answered {
    Answered { status, body: crate::wire::replies::refused(reason) }
}
