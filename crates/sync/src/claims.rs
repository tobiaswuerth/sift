use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_store::catalog::Trial;
use sift_store::failure::Failure;

use crate::report::Shortfall;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mishap {
    pub reason: String,
    pub trial: Option<Trial>,
    pub passing: bool,
}

enum Claim {
    Open,
    Sealed(u64),
    Failed(Mishap),
    WithoutRoom(Shortfall),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claimed {
    Never,
    Pending,
    Failed(Mishap),
    WithoutRoom(Shortfall),
}

#[derive(Default)]
pub struct Claims {
    held: Mutex<HashMap<ContentHash, Claim>>,
}

impl Claims {
    pub fn take(&self, content: &ContentHash, stored: impl FnOnce() -> Result<bool, Failure>) -> Result<bool, Failure> {
        let mut held = locked(&self.held);
        if held.contains_key(content) || stored()? {
            return Ok(false);
        }
        held.insert(*content, Claim::Open);
        Ok(true)
    }

    pub fn seal(&self, segment: u64, contents: &[ContentHash]) {
        let mut held = locked(&self.held);
        for content in contents {
            held.insert(*content, Claim::Sealed(segment));
        }
    }

    pub fn fail(&self, content: &ContentHash, mishap: Mishap) {
        locked(&self.held).insert(*content, Claim::Failed(mishap));
    }

    pub fn lack_room(&self, content: &ContentHash, short: Shortfall) {
        locked(&self.held).insert(*content, Claim::WithoutRoom(short));
    }

    pub fn release(&self, segments: &[u64]) -> HashSet<ContentHash> {
        let mut held = locked(&self.held);
        let sealed = |claim: &Claim| matches!(claim, Claim::Sealed(segment) if segments.contains(segment));
        let released: HashSet<ContentHash> =
            held.iter().filter(|(_, claim)| sealed(claim)).map(|(content, _)| *content).collect();
        held.retain(|content, _| !released.contains(content));
        released
    }

    #[must_use]
    pub fn of(&self, content: &ContentHash) -> Claimed {
        match locked(&self.held).get(content) {
            None => Claimed::Never,
            Some(Claim::Open | Claim::Sealed(_)) => Claimed::Pending,
            Some(Claim::Failed(mishap)) => Claimed::Failed(mishap.clone()),
            Some(Claim::WithoutRoom(short)) => Claimed::WithoutRoom(short.clone()),
        }
    }

    #[must_use]
    pub fn held(&self) -> usize {
        locked(&self.held).len()
    }
}
