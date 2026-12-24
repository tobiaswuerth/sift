use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::fault::StartFault;

pub const SEARCH_PATH: &str = if cfg!(windows) { "PATH" } else { "LD_LIBRARY_PATH" };
const LIST_MARK: &str = if cfg!(windows) { ";" } else { ":" };
const PARTINGS: &[&str] = if cfg!(windows) { &[";"] } else { &[":", ";"] };

#[derive(Clone, Copy, Debug)]
pub struct LibraryPath<'a> {
    pub folder: &'a Path,
    pub inherited: Option<&'a OsStr>,
}

impl LibraryPath<'_> {
    pub(crate) fn path(&self) -> Result<OsString, StartFault> {
        let folder = self.folder.as_os_str();
        let held =
            |parting: &str| folder.as_encoded_bytes().windows(parting.len()).any(|piece| piece == parting.as_bytes());
        if let Some(parting) = PARTINGS.iter().find(|parting| held(parting)) {
            return Err(StartFault::Unsought { folder: self.folder.to_owned(), parting });
        }
        let mut sought = folder.to_owned();
        if let Some(inherited) = self.inherited.filter(|inherited| !inherited.is_empty()) {
            sought.push(LIST_MARK);
            sought.push(inherited);
        }
        Ok(sought)
    }
}
