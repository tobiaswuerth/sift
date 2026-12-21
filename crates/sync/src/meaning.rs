mod pass;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::num::wide;
use sift_encode::{Encoder, WorkerFault};
use sift_index::collection::Collection;
use sift_index::snapshot::Snapshot;
use sift_sched::chain::StageReport;
use sift_sched::pool::{Alongside, Pool, alongside};
use sift_store::failure::Failure;

use crate::merge::joins;

pub(crate) use self::pass::{encode, held, hold, holding, release, specs};

const AIM: Duration = Duration::from_millis(200);
const FIRST: u64 = 1 << 14;
const LEAST_BUDGET: u64 = 1 << 11;
const MOST_BUDGET: u64 = 1 << 18;
pub const MEANING_STAGES: [&str; 3] = ["passages", "tokenize", "encode"];
const ENCODE_ROOMS: [u64; 3] = [1 << 20, 64 << 20, 1 << 22];

struct Stored {
    signs: Vec<u8>,
    codes: Vec<u8>,
}

type Encoded = BTreeMap<u64, BTreeMap<u32, Stored>>;

pub(crate) struct Pass {
    collection: Arc<Collection>,
    encoder: Arc<dyn Encoder>,
    donors: Arc<Snapshot>,
    done: Mutex<Encoded>,
    failed: Mutex<Option<Stopped>>,
    stop: AtomicBool,
    finished: AtomicBool,
    encoded: AtomicU64,
    first: usize,
    whole: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub area: u64,
}

impl Budget {
    #[must_use]
    pub const fn fresh() -> Self {
        Self { area: FIRST }
    }

    #[must_use]
    pub fn admits(&self, rows: usize, longest: u64) -> bool {
        wide(rows).saturating_mul(longest) <= self.area
    }

    #[must_use]
    pub fn tuned(area: u64, spent: Duration) -> Self {
        let nanos = u64::try_from(spent.as_nanos()).unwrap_or(u64::MAX).max(1);
        let aim = u64::try_from(AIM.as_nanos()).unwrap_or(u64::MAX);
        let budget = u128::from(area).saturating_mul(u128::from(aim)).checked_div(u128::from(nanos));
        let limit = budget.map_or(MOST_BUDGET, |budget| u64::try_from(budget).unwrap_or(MOST_BUDGET));
        Self { area: limit.clamp(LEAST_BUDGET, MOST_BUDGET) }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meaning {
    pub encoded: u64,
    pub stages: Vec<StageReport>,
    pub elapsed: Duration,
    pub failed: Option<Stopped>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Model(WorkerFault),
    Store(Failure),
    Broken(String),
}

impl fmt::Display for Stopped {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(fault) => fault.fmt(shown),
            Self::Store(failure) => failure.fmt(shown),
            Self::Broken(reason) => write!(shown, "the encoding stopped on an internal error: {reason}"),
        }
    }
}

pub fn encoded(
    pool: &Pool,
    collection: &Arc<Collection>,
    encoder: &Arc<dyn Encoder>,
    every: Duration,
    seen: &(dyn Fn(Vec<StageReport>) + Sync),
) -> Result<Meaning, Failure> {
    let started = collection.clock().now();
    let snapshot = collection.snapshot();
    let mut alone = Pass::admit(collection, encoder, &snapshot, 0)?;
    alone.whole = true;
    let run = Arc::new(alone);
    let chain = pool.chain(specs(&run));
    seen(chain.report());
    run.feed(&chain, &snapshot);
    let encoding = || pass::encode(&run, &chain);
    let Alongside { main: published, .. } = alongside(vec![encoding], || {
        let mut published = Ok(());
        while published.is_ok() && !chain.wait_dry(every) {
            published = run.attach().map(drop).and_then(|()| joins(collection));
            seen(chain.report());
        }
        run.abandon();
        published
    });
    pool.release(&chain);
    if let Some(reason) = chain.broken() {
        run.fail(Stopped::Broken(reason));
    }
    published?;
    run.attach()?;
    joins(collection)?;
    Ok(Meaning {
        encoded: run.count(),
        stages: chain.report(),
        elapsed: collection.clock().now().since(started),
        failed: run.failed(),
    })
}
