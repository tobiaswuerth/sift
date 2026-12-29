use serde::{Deserialize, Serialize};
use sift_sync::report::Skipped;

pub(crate) fn empty<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct SkippedBody {
    pub(crate) path: String,
    pub(crate) reason: String,
}

pub(crate) fn skipped_bodies<'a>(list: impl IntoIterator<Item = &'a Skipped>) -> Vec<SkippedBody> {
    list.into_iter().map(|each| SkippedBody { path: each.path.clone(), reason: each.reason.clone() }).collect()
}

pub(crate) fn skipped_entries(list: Vec<SkippedBody>) -> Vec<Skipped> {
    list.into_iter().map(|each| Skipped { path: each.path, reason: each.reason }).collect()
}
