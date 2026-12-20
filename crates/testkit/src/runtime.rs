use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::sync::OnceLock;

use sift_infer::session::Runtime;

const LIBRARY: &str = "ORT_DYLIB_PATH";
const MISSING: &str = "ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`";

static SHARED: OnceLock<Result<Runtime, Unopened>> = OnceLock::new();

#[derive(Clone, Debug)]
pub struct Unopened {
    reason: String,
}

impl fmt::Display for Unopened {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(&self.reason)
    }
}

impl Error for Unopened {}

#[must_use]
pub fn library() -> Option<PathBuf> {
    std::env::var_os(LIBRARY).map(PathBuf::from)
}

pub fn open_from(library: Option<PathBuf>) -> Result<Runtime, Unopened> {
    let Some(path) = library else { return Err(Unopened { reason: MISSING.to_owned() }) };
    Runtime::open(&path).map_err(|breakdown| Unopened { reason: breakdown.to_string() })
}

fn opened() -> Result<Runtime, Unopened> {
    open_from(library())
}

pub fn shared() -> Result<&'static Runtime, Unopened> {
    SHARED.get_or_init(opened).as_ref().map_err(Clone::clone)
}
