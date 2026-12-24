use std::path::PathBuf;

use sift_store::catalog::Stamp;
use sift_store::failure::Failure;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub size: u64,
    pub changed: u64,
}

#[derive(Debug, Default)]
pub struct Listing {
    pub files: Vec<Listed>,
    pub folders: Vec<String>,
    pub unnamed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extract {
    pub bytes: Vec<u8>,
    pub stamp: Stamp,
}

pub trait Source: Send + Sync {
    fn list(&self, folder: &str) -> Result<Listing, Failure>;
    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure>;

    fn local(&self, _path: &str) -> Option<PathBuf> {
        None
    }
}
