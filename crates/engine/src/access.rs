use std::collections::BTreeSet;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::secret::same;

use crate::config::check_name;
use crate::fault::Fault;

const SEARCH: &str = "search";
const READ: &str = "read";
const SYNC: &str = "sync";
pub(crate) const NO_SYNC: &str = "this token may search and read its collections but may not sync";
const UNSCOPED: &str = "a token must name at least one collection";
const UNMINTED: &str = "no token was made: its text or its salt came out empty";
const UNSEALED: &str = "a token is kept with its salt and its salted hash of 64 hex digits, and one of them is missing";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    pub sync: bool,
}

impl Rights {
    #[must_use]
    pub fn words(self) -> Vec<&'static str> {
        if self.sync { vec![SEARCH, READ, SYNC] } else { vec![SEARCH, READ] }
    }

    pub fn named(words: &[String]) -> Result<Self, Fault> {
        let mut sync = false;
        for word in words {
            match word.as_str() {
                SEARCH | READ => {}
                SYNC => sync = true,
                other => {
                    return Err(Fault::Refused(format!(
                        "`{other}` is no right: the rights are {SEARCH}, {READ} and {SYNC}"
                    )));
                }
            }
        }
        Ok(Self { sync })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    collections: BTreeSet<String>,
    rights: Rights,
}

impl Grant {
    pub fn new(collections: Vec<String>, rights: Rights) -> Result<Self, Fault> {
        if collections.is_empty() {
            return Err(Fault::Refused(UNSCOPED.to_owned()));
        }
        collections.iter().try_for_each(|name| check_name(name))?;
        Ok(Self { collections: collections.into_iter().collect(), rights })
    }

    #[must_use]
    pub const fn collections(&self) -> &BTreeSet<String> {
        &self.collections
    }

    #[must_use]
    pub const fn rights(&self) -> Rights {
        self.rights
    }

    fn without(mut self, collection: &str) -> Option<Self> {
        self.collections.remove(collection);
        (!self.collections.is_empty()).then_some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    grant: Grant,
    salt: String,
    hash: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Granted {
    Everything,
    Scoped { collections: Vec<String>, sync: bool },
}

impl Credential {
    pub(crate) fn stored(grant: Grant, salt: String, hash: &str) -> Result<Self, Fault> {
        let hash = ContentHash::parsed(hash).filter(|_| !salt.is_empty());
        hash.map(|hash| Self { grant, salt, hash }).ok_or_else(|| Fault::Refused(UNSEALED.to_owned()))
    }

    pub(crate) fn sealed(grant: Grant, salt: String, secret: &str) -> Result<Self, Fault> {
        if secret.is_empty() || salt.is_empty() {
            return Err(Fault::Failed(UNMINTED.to_owned()));
        }
        let hash = digest(&salt, secret);
        Ok(Self { grant, salt, hash })
    }

    #[must_use]
    pub const fn grant(&self) -> &Grant {
        &self.grant
    }

    pub(crate) fn sealed_like(&self, other: &Self) -> bool {
        self.salt == other.salt && self.hash == other.hash
    }

    pub(crate) fn salt(&self) -> &str {
        &self.salt
    }

    pub(crate) const fn hash(&self) -> ContentHash {
        self.hash
    }

    pub(crate) fn matches(&self, given: &str) -> bool {
        same(&digest(&self.salt, given).to_string(), &self.hash.to_string())
    }

    pub(crate) fn reach(&self) -> Granted {
        Granted::Scoped { collections: self.grant.collections.iter().cloned().collect(), sync: self.grant.rights.sync }
    }

    pub(crate) fn without(self, collection: &str) -> Option<Self> {
        Some(Self { grant: self.grant.without(collection)?, ..self })
    }
}

impl Granted {
    #[must_use]
    pub fn admits(&self, name: &str) -> bool {
        match self {
            Self::Everything => true,
            Self::Scoped { collections, .. } => collections.iter().any(|held| held == name),
        }
    }

    #[must_use]
    pub const fn may_sync(&self) -> bool {
        match self {
            Self::Everything => true,
            Self::Scoped { sync, .. } => *sync,
        }
    }
}

fn digest(salt: &str, secret: &str) -> ContentHash {
    let mut hashing = Hashing::default();
    hashing.add(salt.as_bytes());
    hashing.add(secret.as_bytes());
    hashing.done()
}
