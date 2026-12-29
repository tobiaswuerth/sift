mod orphans;
mod staying;
mod allocating;
mod caps;
mod consulting;
mod detached;
mod devices;
mod drivers;
#[cfg(windows)]
mod fallback;
mod quitting;
mod searching;
mod telemetry;
mod working;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;
