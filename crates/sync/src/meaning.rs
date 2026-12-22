use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::chain::StageReport;
use sift_sched::pool::{Alongside, Pool, alongside};
use sift_store::failure::Failure;

use crate::encode::{encode, specs};
use crate::merge::joins;
use crate::pass::{Pass, Stopped};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meaning {
    pub encoded: u64,
    pub stages: Vec<StageReport>,
    pub elapsed: Duration,
    pub failed: Option<Stopped>,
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
    let encoding = || encode(&run, &chain);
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
