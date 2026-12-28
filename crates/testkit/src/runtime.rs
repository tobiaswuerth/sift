use std::error::Error;
use std::ffi::OsStr;
use std::fmt;
use std::path::PathBuf;
use std::sync::OnceLock;

use sift_infer::session::Runtime;

pub(crate) const LIBRARY: &str = "ORT_DYLIB_PATH";
const MISSING: &str = "ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`";
#[cfg(unix)]
const TELEMETRY: &str = "ORT_DISABLE_TELEMETRY";
const LOUD: &str = "the runtime would send telemetry from this test: set ORT_DISABLE_TELEMETRY=1, as the gate does";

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

pub fn refuse_loud(telemetry: Option<&OsStr>) -> Result<(), Unopened> {
    if telemetry.is_some_and(|set| set == "1") { Ok(()) } else { Err(Unopened { reason: LOUD.to_owned() }) }
}

fn opened() -> Result<Runtime, Unopened> {
    #[cfg(unix)]
    refuse_loud(std::env::var_os(TELEMETRY).as_deref())?;
    open_from(library())
}

pub fn shared() -> Result<&'static Runtime, Unopened> {
    SHARED.get_or_init(opened).as_ref().map_err(Clone::clone)
}
