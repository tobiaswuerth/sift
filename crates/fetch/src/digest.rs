use aws_lc_rs::digest::{Context, SHA256};
use sift_core::hash::ContentHash;

pub(crate) struct Digesting(Context);

impl Default for Digesting {
    fn default() -> Self {
        Self(Context::new(&SHA256))
    }
}

impl Digesting {
    pub(crate) fn add(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub(crate) fn fits(self, digest: &str) -> bool {
        let made = self.0.finish();
        ContentHash::parsed(digest).is_some_and(|wanted| wanted.bytes().as_slice() == made.as_ref())
    }
}
