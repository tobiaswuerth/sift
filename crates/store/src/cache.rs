use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use sift_core::num::{far, wide};

use crate::shards::Shards;

const SHARD_ROOM: u64 = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockKey {
    pub file: u64,
    pub block: u64,
}

struct Resident {
    block: Arc<[u8]>,
    used: u64,
}

#[derive(Default)]
struct Lru {
    blocks: HashMap<BlockKey, Resident>,
    order: BTreeMap<u64, BlockKey>,
    tick: u64,
    bytes: u64,
}

impl Lru {
    const fn touch(&mut self) -> u64 {
        self.tick = self.tick.saturating_add(1);
        self.tick
    }
}

pub struct Cache {
    shards: Shards<Lru>,
    room: u64,
    ahead: bool,
}

impl Cache {
    #[must_use]
    pub fn new(budget: u64) -> Self {
        let shards = budget.div_ceil(SHARD_ROOM).max(1);
        Self { shards: Shards::new(far(shards)), room: budget.div_euclid(shards), ahead: false }
    }

    #[must_use]
    pub fn reading_ahead(budget: u64) -> Self {
        Self { ahead: true, ..Self::new(budget) }
    }

    pub(crate) const fn reads_ahead(&self) -> bool {
        self.ahead
    }

    #[must_use]
    pub fn get(&self, key: BlockKey) -> Option<Arc<[u8]>> {
        let mut guard = self.shards.of(&key);
        let held = &mut *guard;
        let tick = held.touch();
        let resident = held.blocks.get_mut(&key)?;
        held.order.remove(&std::mem::replace(&mut resident.used, tick));
        held.order.insert(tick, key);
        Some(Arc::clone(&resident.block))
    }

    #[must_use]
    pub fn holds(&self, key: BlockKey) -> bool {
        self.shards.of(&key).blocks.contains_key(&key)
    }

    pub fn put(&self, key: BlockKey, block: &Arc<[u8]>) {
        let mut guard = self.shards.of(&key);
        let held = &mut *guard;
        let tick = held.touch();
        if let Entry::Vacant(place) = held.blocks.entry(key) {
            place.insert(Resident { block: Arc::clone(block), used: tick });
            held.bytes = held.bytes.saturating_add(wide(block.len()));
            held.order.insert(tick, key);
        }
        while held.bytes > self.room {
            let evicted = held.order.pop_first().and_then(|(_, first)| held.blocks.remove(&first));
            held.bytes = held.bytes.saturating_sub(evicted.map_or(held.bytes, |resident| wide(resident.block.len())));
        }
    }
}
