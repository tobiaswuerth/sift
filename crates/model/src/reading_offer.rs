use sift_core::hash::ContentHash;

use crate::offered::{ModelKind, Provided};
use crate::reading_folder::joined_names;

pub const READER_NAME: &str = "ocr-1";
const BESIDE_THE_NEEDED: [ModelKind; 2] = [ModelKind::Lines, ModelKind::Describing];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingOffer<'a> {
    parts: Vec<&'a Provided>,
}

impl<'a> ReadingOffer<'a> {
    #[must_use]
    pub fn among(entries: &'a [Provided]) -> Option<Self> {
        let part = |kind: ModelKind| entries.iter().find(|entry| entry.kind == kind);
        let needed = [part(ModelKind::Reading)?, part(ModelKind::Layout)?];
        Some(Self { parts: needed.into_iter().chain(BESIDE_THE_NEEDED.into_iter().filter_map(part)).collect() })
    }

    #[must_use]
    pub fn parts(&self) -> &[&'a Provided] {
        &self.parts
    }

    #[must_use]
    pub fn folder(&self) -> String {
        let names: Vec<ContentHash> = self.parts.iter().filter_map(|part| ContentHash::parsed(part.hash)).collect();
        joined_names(&names).to_string()
    }
}
