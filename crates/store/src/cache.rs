use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::wide;

pub type Key = (u64, u64);

#[derive(Default)]
struct Held {
    blocks: HashMap<Key, (Arc<[u8]>, u64)>,
    order: BTreeMap<u64, Key>,
    tick: u64,
    bytes: u64,
}

pub struct Cache {
    held: Mutex<Held>,
    budget: u64,
}

impl Cache {
    #[must_use]
    pub fn new(budget: u64) -> Self {
        Self { held: Mutex::default(), budget }
    }

    #[must_use]
    pub fn get(&self, key: Key) -> Option<Arc<[u8]>> {
        let mut guard = locked(&self.held);
        let held = &mut *guard;
        held.tick += 1;
        let (block, used) = held.blocks.get_mut(&key)?;
        held.order.remove(&std::mem::replace(used, held.tick));
        held.order.insert(held.tick, key);
        Some(Arc::clone(block))
    }

    pub fn put(&self, key: Key, block: &Arc<[u8]>) {
        let mut guard = locked(&self.held);
        let held = &mut *guard;
        held.tick += 1;
        if let Entry::Vacant(place) = held.blocks.entry(key) {
            place.insert((Arc::clone(block), held.tick));
            held.bytes += wide(block.len());
            held.order.insert(held.tick, key);
        }
        while held.bytes > self.budget {
            let oldest = held.order.pop_first().and_then(|(_, key)| held.blocks.remove(&key));
            held.bytes -= oldest.map_or(held.bytes, |(block, _)| wide(block.len()));
        }
    }
}
