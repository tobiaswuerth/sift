use std::path::PathBuf;

const PDF_LIBRARY: &str = "PDFIUM_DYLIB_PATH";

#[must_use]
pub fn library() -> Option<PathBuf> {
    std::env::var_os(PDF_LIBRARY).map(PathBuf::from)
}
