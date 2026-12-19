use std::path::PathBuf;

const LIBRARY: &str = "ORT_DYLIB_PATH";

#[must_use]
pub fn library() -> Option<PathBuf> {
    std::env::var_os(LIBRARY).map(PathBuf::from)
}
