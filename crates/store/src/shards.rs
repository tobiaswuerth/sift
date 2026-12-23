use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher, Hash};
use std::sync::{Mutex, MutexGuard};

use sift_core::held::locked;
use sift_core::num::{far, wide};

pub(crate) struct Shards<T> {
    first: Mutex<T>,
    others: Box<[Mutex<T>]>,
}

impl<T: Default> Shards<T> {
    pub(crate) fn new(count: usize) -> Self {
        Self { first: Mutex::default(), others: (1..count).map(|_| Mutex::default()).collect() }
    }
}

impl<T> Shards<T> {
    pub(crate) fn of(&self, key: &(impl Hash + ?Sized)) -> MutexGuard<'_, T> {
        let count = wide(self.others.len()).saturating_add(1);
        let place = BuildHasherDefault::<DefaultHasher>::default().hash_one(key).checked_rem(count);
        locked(place.and_then(|place| self.others.get(far(place))).unwrap_or(&self.first))
    }

    pub(crate) fn each(&self) -> impl Iterator<Item = MutexGuard<'_, T>> {
        std::iter::once(&self.first).chain(&self.others).map(locked)
    }
}
