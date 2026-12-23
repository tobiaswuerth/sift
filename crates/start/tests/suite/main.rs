mod allocating;
mod caps;
mod fallback;
mod orphans;
mod quitting;
mod telemetry;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;
