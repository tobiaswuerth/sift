use std::sync::Arc;

use hyper::StatusCode;
use sift_engine::fault::Fault;

pub(crate) const JSON: &str = "application/json";

pub(crate) struct Inbound {
    pub(crate) path: String,
    pub(crate) bearer: String,
    pub(crate) body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HttpStatus {
    Ok,
    BadRequest,
    Unauthorized,
    NotFound,
    MethodNotAllowed,
    Failed,
    BadGateway,
    Busy,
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
            Self::BadGateway => StatusCode::BAD_GATEWAY,
            Self::Busy => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

pub(crate) struct Answered {
    pub(crate) status: HttpStatus,
    pub(crate) body: Vec<u8>,
}

pub(crate) struct Received {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
}

pub(crate) type Handler = Arc<dyn Fn(&Inbound) -> Answered + Send + Sync>;

#[derive(Debug)]
pub(crate) enum Posted {
    Unreachable(String),
    Gone(String),
    Failed(String),
}

impl From<Posted> for Fault {
    fn from(posted: Posted) -> Self {
        match posted {
            Posted::Unreachable(reason) | Posted::Gone(reason) => Self::Unreachable(reason),
            Posted::Failed(reason) => Self::Failed(reason),
        }
    }
}

pub(crate) struct Post<'a> {
    pub(crate) address: &'a str,
    pub(crate) path: &'a str,
    pub(crate) token: &'a str,
    pub(crate) body: &'a [u8],
}

pub(crate) fn refused(status: HttpStatus, reason: &str) -> Answered {
    Answered { status, body: crate::wire::replies::refused(reason) }
}

#[must_use]
pub(crate) fn same(one: &str, other: &str) -> bool {
    let differ = one.bytes().zip(other.bytes()).fold(0_u8, |differ, (one, other)| differ | (one ^ other));
    !one.is_empty() && one.len() == other.len() && differ == 0
}
