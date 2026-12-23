use std::collections::HashMap;
use std::sync::Mutex;

use sift_core::held::locked;
use sift_core::num::thin;
use sift_store::shards::Shards;

const SHARD_COUNT: usize = 64;

pub type AddressHash = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner(u32);

impl Owner {
    pub const FILE: Self = Self(0);
}

pub struct Addresses {
    owners: Shards<HashMap<AddressHash, Owner>>,
    files: Mutex<HashMap<String, Owner>>,
}

impl Default for Addresses {
    fn default() -> Self {
        Self { owners: Shards::new(SHARD_COUNT), files: Mutex::default() }
    }
}

impl Addresses {
    pub fn owner(&self, file: &str) -> Owner {
        let mut files = locked(&self.files);
        if let Some(owner) = files.get(file) {
            return *owner;
        }
        let owner = Owner(thin(files.len()).saturating_add(1));
        files.insert(file.to_owned(), owner);
        owner
    }

    pub fn hold(&self, address: u128, owner: Owner) {
        let place = address.to_le_bytes();
        self.owners.of(&place).insert(place, owner);
    }

    #[must_use]
    pub fn held_by(&self, address: u128) -> Option<Owner> {
        let place = address.to_le_bytes();
        self.owners.of(&place).get(&place).copied()
    }
}
