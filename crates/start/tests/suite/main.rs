mod allocating;
mod caps;
mod fallback;
mod orphans;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;
