use std::sync::Arc;
use std::time::Duration;

use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_sched::chain::StageReport;
use sift_sched::pool::{Alongside, Pool, alongside};
use sift_store::failure::Failure;

use crate::attach::{attach, forget_withheld, name_withheld};
use crate::encode::{encode, specs};
use crate::feed::feed;
use crate::merge::joins;
use crate::pass::{Footing, Pass, Stopped, ending};
use crate::promise::at_hand;
use crate::work::{Enlisted, settled};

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
    let mut alone = Pass::admit(collection, &at_hand(Arc::clone(encoder)), &snapshot, Footing::default());
    alone.fits(encoder)?;
    alone.loan.keep(encoder);
    alone.whole = true;
    let run = Arc::new(alone);
    let enlisted = Enlisted::with(pool, specs(&run));
    let chain = Arc::clone(&enlisted.chain);
    seen(chain.report());
    feed(&run, &chain, &snapshot, encoder);
    let encoding = || encode(&run, &chain);
    let Alongside { main: ended, .. } = alongside(vec![encoding], || {
        let ending = ending(&run);
        let mut published = Ok(());
        while published.is_ok() && !chain.wait_dry(every) {
            published = attach(&run).map(drop).and_then(|()| joins(collection));
            seen(chain.report());
        }
        let sound = || chain.broken().is_none();
        let ended = published.and_then(|()| attach(&run));
        let ended = ended.and_then(|_| if sound() { name_withheld(&run) } else { Ok(()) });
        drop(ending);
        ended
    });
    let left = enlisted.leave();
    if let Some(reason) = chain.broken() {
        run.fail(Stopped::Broken(reason));
    }
    let forgotten = forget_withheld(&run);
    settled(ended.and(forgotten), left, &collection.folder().to_string_lossy())?;
    joins(collection)?;
    Ok(Meaning {
        encoded: run.count(),
        stages: chain.report(),
        elapsed: collection.clock().now().since(started),
        failed: run.failed(),
    })
}
