mod allocating;
mod caps;
mod fallback;

pub(crate) type Tested = Result<(), Box<dyn std::error::Error>>;
