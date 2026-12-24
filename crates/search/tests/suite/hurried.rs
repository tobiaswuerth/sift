use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_sched::pool::Pool;
use sift_search::answer::{LATE, Learned, Refusal, Request};
use sift_search::{Counted, search_counted};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::kit::Kit;

const AMPLE: u64 = 4_096;

pub(crate) struct Hurried {
    kit: Kit,
    ticking: Arc<Ticking>,
    idle: Pool,
}

pub(crate) fn late(counted: &Counted) -> bool {
    counted.answer.partial.as_deref().is_some_and(|told| told.ends_with(LATE))
}

impl Hurried {
    pub(crate) fn over(
        ticking: Arc<Ticking>,
        fill: impl FnOnce(&Kit) -> Result<(), Box<dyn std::error::Error>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
        fill(&kit)?;
        kit.pool.close()?;
        ticking.tick(Duration::from_micros(1));
        Ok(Self { kit, ticking, idle: Pool::start(0, Arc::new(Still::default()))? })
    }

    pub(crate) fn within(&self, queries: &[String], budget: u64) -> Result<Counted, Refusal> {
        let request = Request { queries: queries.to_vec(), compact: true, ..Request::one("", 1_000_000) };
        let deadline = Deadline::within(self.ticking.as_ref(), Duration::from_micros(budget));
        search_counted(&self.idle, &self.kit.scopes(), &request, deadline, &Learned::default())
    }

    pub(crate) fn least(&self, queries: &[String], reached: impl Fn(&Counted) -> bool) -> Result<u64, Refusal> {
        assert!(reached(&self.within(queries, AMPLE)?), "never reached");
        let (mut under, mut over) = (0, AMPLE);
        while under < over {
            let middle = u64::midpoint(under, over);
            if reached(&self.within(queries, middle)?) {
                over = middle;
            } else {
                under = middle.saturating_add(1);
            }
        }
        Ok(over)
    }
}
