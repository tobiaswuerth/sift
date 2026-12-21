use sift_core::hash::{ContentHash, Hashing};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    pub sync: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    pub collections: Vec<String>,
    pub rights: Rights,
    pub salt: String,
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Granted {
    Everything,
    Scoped { collections: Vec<String>, sync: bool },
}

impl Credential {
    #[must_use]
    pub fn sealed(collections: Vec<String>, rights: Rights, salt: String, secret: &str) -> Self {
        let hash = digest(&salt, secret).to_string();
        Self { collections, rights, salt, hash }
    }

    #[must_use]
    pub fn matches(&self, given: &str) -> bool {
        same(&digest(&self.salt, given).to_string(), &self.hash)
    }

    #[must_use]
    pub fn reach(&self) -> Granted {
        Granted::Scoped { collections: self.collections.clone(), sync: self.rights.sync }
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

#[must_use]
pub fn same(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    let length = one.len().max(other.len());
    let differ = (0..length).fold(one.len() ^ other.len(), |differ, at| {
        let left = one.get(at).copied().unwrap_or_default();
        let right = other.get(at).copied().unwrap_or_default();
        differ | usize::from(left ^ right)
    });
    !one.is_empty() && differ == 0
}
