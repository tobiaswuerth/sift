mod allocating;
mod caps;
mod consulting;
mod detached;
#[cfg(windows)]
mod fallback;
mod orphans;
mod quitting;
mod searching;
mod telemetry;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;
