use std::collections::{HashMap, hash_map};
use std::sync::Mutex;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::{at, thin};
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::shards::Shards;

const SHARD_COUNT: usize = 64;
const OUT_OF_NUMBERS: &str = "one sync cannot tell more than 4,294,967,295 files that hold others apart: \
                        divide the folder among several collections";

pub type AddressHash = [u8; 16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner(u32);

impl Owner {
    pub const FILE: Self = Self(0);

    pub fn numbered(file: &str, before: usize) -> Result<Self, Failure> {
        if before >= at(u32::MAX) {
            return Err(Failure::Refused { path: file.into(), reason: OUT_OF_NUMBERS.to_owned() });
        }
        Ok(Self(thin(before).saturating_add(1)))
    }
}

pub(crate) fn shared_address(path: &str) -> Option<u128> {
    path.contains('#').then(|| ContentHash::of(path.as_bytes()).short())
}

pub type Owners = HashMap<AddressHash, Owner>;

pub struct Addresses {
    owners: Shards<Owners>,
    files: Mutex<HashMap<String, Owner>>,
}

impl Default for Addresses {
    fn default() -> Self {
        Self { owners: Shards::new(SHARD_COUNT), files: Mutex::default() }
    }
}

impl Addresses {
    pub fn owner(&self, file: &str) -> Result<Owner, Failure> {
        let mut files = locked(&self.files);
        if let Some(owner) = files.get(file) {
            return Ok(*owner);
        }
        let owner = Owner::numbered(file, files.len())?;
        files.insert(file.to_owned(), owner);
        Ok(owner)
    }

    pub fn take(&self, address: u128, owner: Owner) -> Option<Owner> {
        let place = address.to_le_bytes();
        match self.owners.of(&place).entry(place) {
            hash_map::Entry::Occupied(held) => Some(*held.get()),
            hash_map::Entry::Vacant(free) => {
                free.insert(owner);
                None
            }
        }
    }

    pub(crate) fn forget(&self, address: u128) {
        let place = address.to_le_bytes();
        self.owners.of(&place).remove(&place);
    }

    pub fn forget_in_store(&self, rows: &[Entry]) {
        let entered = rows.iter().filter(|entry| entry.state != State::Gone);
        entered.filter_map(|entry| shared_address(&entry.path)).for_each(|address| self.forget(address));
    }
}
