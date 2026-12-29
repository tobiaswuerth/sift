use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_store::catalog::Stamp;
use sift_store::holds::HeldPath;

use crate::within::{RECORD, unescaped};
use crate::work::PageHolder;

#[derive(Clone, Copy, Default)]
struct PathMet {
    held_earlier: bool,
    holds: Option<ContentHash>,
}

#[derive(Default)]
pub(crate) struct HeldPaths {
    met: Mutex<HashMap<ContentHash, PathMet>>,
    stamps: Mutex<HashMap<String, Stamp>>,
    unserved: Mutex<BTreeSet<String>>,
}

impl HeldPaths {
    pub(crate) fn note_listing(&self, held: &HeldPath) {
        let path = ContentHash::of(held.path.as_bytes());
        locked(&self.met).entry(path).or_insert_with(|| {
            locked(&self.unserved).insert(held.path.clone());
            PathMet { held_earlier: true, holds: None }
        });
    }

    pub(crate) fn note_held(&self, held: &HeldPath) -> bool {
        locked(&self.unserved).remove(&held.path);
        let mut met = locked(&self.met);
        let path = met.entry(ContentHash::of(held.path.as_bytes())).or_default();
        path.holds.replace(held.content) != Some(held.content)
    }

    pub(crate) fn was_listed(&self, path: &str) -> bool {
        locked(&self.met).contains_key(&ContentHash::of(path.as_bytes()))
    }

    pub(crate) fn is_held(&self, path: &str) -> bool {
        locked(&self.met).get(&ContentHash::of(path.as_bytes())).is_some_and(|met| met.holds.is_some())
    }

    pub(crate) fn held_earlier(&self, path: &str, content: &ContentHash) -> bool {
        let met = locked(&self.met).get(&ContentHash::of(path.as_bytes())).copied();
        met.is_some_and(|met| met.held_earlier && met.holds == Some(*content))
    }

    pub(crate) fn unserved(&self) -> BTreeSet<String> {
        std::mem::take(&mut locked(&self.unserved))
    }

    pub(crate) fn note_stamp(&self, file: &str, stamp: Stamp) {
        locked(&self.stamps).insert(file.to_owned(), stamp);
    }

    pub(crate) fn holder(&self, held: HeldPath) -> Option<PageHolder> {
        let HeldPath { path, stamp, .. } = held;
        let stamps = locked(&self.stamps);
        if stamp != RECORD {
            let stamp = stamps.get(&path).copied().unwrap_or(stamp);
            return Some(PageHolder { path, within: String::new(), stamp });
        }
        let (file, name) = path.rsplit_once('#')?;
        Some(PageHolder { path: file.to_owned(), within: unescaped(name), stamp: *stamps.get(file)? })
    }
}
