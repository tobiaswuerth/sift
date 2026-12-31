use std::path::{Path, PathBuf};

use sift_engine::home::PACKAGES;
use sift_model::offered::{ModelKind, Provided};
use sift_model::reading_offer::{READER_NAME, ReadingOffer};

use crate::models::ModelRole;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModelOffered<'a> {
    pub(crate) name: &'a str,
    pub(crate) shelf: PathBuf,
    pub(crate) place: PathBuf,
    pub(crate) parts: Vec<&'a Provided>,
}

fn alone(entry: &Provided) -> ModelOffered<'_> {
    let shelf = PathBuf::from(PACKAGES);
    ModelOffered { name: entry.name, place: shelf.join(entry.hash), shelf, parts: vec![entry] }
}

fn together<'a>(offer: &ReadingOffer<'a>) -> ModelOffered<'a> {
    let shelf = Path::new(PACKAGES).join(offer.folder());
    ModelOffered { name: READER_NAME, place: shelf.clone(), shelf, parts: offer.parts().to_vec() }
}

pub(crate) fn offers(entries: &[Provided], role: ModelRole) -> Vec<ModelOffered<'_>> {
    let of = |kind: ModelKind| entries.iter().filter(|entry| entry.kind == kind).map(alone).collect();
    match role {
        ModelRole::Encoder => of(ModelKind::Embedding),
        ModelRole::Ranker => of(ModelKind::Ranking),
        ModelRole::Reader => ReadingOffer::among(entries).iter().map(together).collect(),
    }
}
