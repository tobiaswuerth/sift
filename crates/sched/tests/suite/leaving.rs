use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Stint;
use sift_core::time::Deadline;
use sift_sched::pool::{Job, Pool};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Told = Arc<Mutex<Vec<&'static str>>>;

const LONG: Duration = Duration::from_secs(30);

struct Two {
    pool: Arc<Pool>,
    told: Told,
    theirs_began: Arc<Latch>,
    theirs_may_end: Arc<Latch>,
}

impl Two {
    fn new() -> std::io::Result<Self> {
        let (theirs_began, theirs_may_end) = (Arc::default(), Arc::default());
        let pool = Arc::new(Pool::start(0, Arc::new(Still::default()))?);
        Ok(Self { pool, told: Told::default(), theirs_began, theirs_may_end })
    }

    fn mine(&self) -> Job<()> {
        let (told, theirs) = (Arc::clone(&self.told), Arc::clone(&self.theirs_began));
        Box::new(move || {
            locked(&told).push("mine");
            theirs.closed_after(LONG);
        })
    }

    fn theirs(&self) -> [Job<()>; 2] {
        let (told, began, may_end) =
            (Arc::clone(&self.told), Arc::clone(&self.theirs_began), Arc::clone(&self.theirs_may_end));
        let late = Arc::clone(&self.told);
        let first = move || {
            locked(&told).push("their first");
            began.release();
            may_end.closed_after(LONG);
        };
        [Box::new(first), Box::new(move || locked(&late).push("their second"))]
    }

    fn told_after(&self, mine: impl FnOnce() + Send, theirs: impl FnOnce() + Send) -> Vec<&'static str> {
        std::thread::scope(|scope| {
            let asking = scope.spawn(mine);
            until(|| !locked(&self.told).is_empty());
            scope.spawn(theirs);
            until(|| asking.is_finished());
            let told = locked(&self.told).clone();
            self.theirs_may_end.release();
            told
        })
    }
}

#[test]
fn a_request_whose_jobs_are_done_leaves_the_jobs_of_others_to_them() -> Tested {
    let two = Two::new()?;
    let clock = Still::default();
    let (soon, later) = (Deadline::within(&clock, LONG), Deadline::within(&clock, LONG * 2));
    let asked =
        |deadline: Deadline, jobs: Vec<Job<()>>| assert!(two.pool.urgent(deadline, jobs).iter().all(Result::is_ok));
    let told = two.told_after(|| asked(soon, vec![two.mine()]), || asked(later, two.theirs().into()));
    assert_eq!(told, ["mine", "their first"]);
    assert_eq!(*locked(&two.told), ["mine", "their first", "their second"]);
    Ok(())
}

#[test]
fn a_caller_whose_shared_work_is_done_leaves_the_shared_work_of_others_to_them() -> Tested {
    let two = Two::new()?;
    let helpers = two.pool.spare();
    let shared = |stints: Vec<Stint>| assert_eq!(helpers.share(stints), Ok(()));
    let told = two.told_after(|| shared(vec![two.mine()]), || shared(two.theirs().into()));
    assert_eq!(told, ["mine", "their first"]);
    assert_eq!(*locked(&two.told), ["mine", "their first", "their second"]);
    Ok(())
}
