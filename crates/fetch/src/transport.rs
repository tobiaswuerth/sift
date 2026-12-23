use std::io::Read;
use std::time::Duration;

pub const SECURE: &str = "https://";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slice {
    pub first: u64,
    pub whole: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Download<'a> {
    pub address: &'a str,
    pub slice: Option<Slice>,
    pub from: u64,
    pub length: u64,
    pub patience: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Served {
    Whole,
    Part { from: u64 },
    Moved(String),
    Refused(u16),
    Missized { length: u64, said: u64 },
    Encoded(String),
}

pub struct Arrival {
    pub answered: Served,
    pub body: Box<dyn Read + Send>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hurdle {
    Network,
    Greeting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreached {
    pub hurdle: Hurdle,
    pub host: String,
    pub cause: String,
}

pub trait Transport: Send + Sync {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached>;
}
