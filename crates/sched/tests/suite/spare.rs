use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::{Stint, Unfinished};
use sift_core::time::{Clock, Deadline};
use sift_sched::chain::{By, Spec, Step, Unit};
use sift_sched::pool::{Job, Naps, Pool, Task, spawned};
use sift_sched::spare::MOST_SPARE;
use sift_testkit::clock::{Counting, Still, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Told = Arc<Mutex<Vec<String>>>;

const LONG: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_millis(20);

struct Held {
    pool: Arc<Pool>,
    worker: Arc<Mutex<Option<Task>>>,
}

fn held_back(clock: Arc<dyn Clock>) -> Result<Held, Box<dyn std::error::Error>> {
    let worker: Arc<Mutex<Option<Task>>> = Arc::default();
    let keeping = Arc::clone(&worker);
    let staffing = move |_: String, work: Task| {
        *locked(&keeping) = Some(work);
        Ok(())
    };
    let pool = Arc::new(Pool::paced(1, clock, Naps { idle: LONG, patience: LONG }, &staffing)?);
    Ok(Held { pool, worker })
}

fn start(held: &Held) -> Result<(), Box<dyn std::error::Error>> {
    let task = locked(&held.worker).take().ok_or("a stored task")?;
    spawned("sift-test-worker", task)?;
    Ok(())
}

fn telling(told: &Told, word: &str) -> Stint {
    let (told, word) = (Arc::clone(told), word.to_owned());
    Box::new(move || locked(&told).push(word))
}

fn waiting(told: &Told, word: &str, latch: &Arc<Latch>) -> Stint {
    let (told, word, latch) = (Arc::clone(told), word.to_owned(), Arc::clone(latch));
    Box::new(move || {
        locked(&told).push(format!("{word} began"));
        latch.closed_after(LONG);
        locked(&told).push(format!("{word} ended"));
    })
}

#[test]
fn work_shared_with_a_pool_without_workers_is_done_by_the_caller_in_order() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let told = Told::default();
    let helpers = pool.spare();
    assert_eq!(helpers.hands(), 1);
    assert_eq!(helpers.share(vec![telling(&told, "a"), telling(&told, "b"), telling(&told, "c")]), Ok(()));
    assert_eq!(*locked(&told), ["a", "b", "c"]);
    assert_eq!(helpers.share(Vec::new()), Ok(()));
    pool.close()?;
    Ok(())
}

#[test]
fn shared_work_beyond_what_may_wait_for_a_worker_is_done_by_the_caller_at_once() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let told = Told::default();
    let stints = (0..MOST_SPARE.saturating_add(2)).map(|number| telling(&told, &number.to_string()));
    assert_eq!(pool.spare().share(stints.collect()), Ok(()));
    pool.close()?;
    let done = locked(&told);
    let first: Vec<String> = done.iter().take(3).cloned().collect();
    assert_eq!(first, [MOST_SPARE.to_string(), MOST_SPARE.saturating_add(1).to_string(), "0".to_owned()]);
    assert_eq!((done.len(), done.last().cloned()), (1_026, Some("1023".to_owned())));
    Ok(())
}

#[test]
fn an_idle_worker_takes_shared_work_beside_the_caller() -> Tested {
    let pool = Arc::new(Pool::start(1, Arc::new(Still::default()))?);
    let (told, first, second) = (Told::default(), Arc::new(Latch::default()), Arc::new(Latch::default()));
    let helpers = pool.spare();
    assert_eq!(helpers.hands(), 2);
    let stints = vec![waiting(&told, "one", &first), waiting(&told, "two", &second)];
    let sharing = std::thread::spawn(move || helpers.share(stints));
    until(|| locked(&told).len() == 2);
    let both = locked(&told).clone();
    second.release();
    first.release();
    let ended = sharing.join().map_err(|_error| "the sharer unwound")?;
    pool.close()?;
    assert_eq!(ended, Ok(()));
    assert_eq!(both.iter().filter(|word| word.ends_with("began")).count(), 2);
    assert_eq!(locked(&told).len(), 4);
    Ok(())
}

#[test]
fn the_caller_waits_for_shared_work_that_a_worker_is_still_doing() -> Tested {
    let clock = Arc::new(Counting::default());
    let held = held_back(Arc::<Counting>::clone(&clock))?;
    let (told, first, second) = (Told::default(), Arc::new(Latch::default()), Arc::new(Latch::default()));
    let helpers = held.pool.spare();
    let stints = vec![waiting(&told, "mine", &first), waiting(&told, "theirs", &second)];
    let sharing = std::thread::spawn(move || helpers.share(stints));
    until(|| locked(&told).len() == 1);
    start(&held)?;
    until(|| locked(&told).len() == 2);
    let before = clock.reads();
    first.release();
    until(|| clock.reads() > before);
    let waited = locked(&told).clone();
    second.release();
    let ended = sharing.join().map_err(|_error| "the sharer unwound")?;
    held.pool.close()?;
    assert_eq!(ended, Ok(()));
    assert_eq!(waited, ["mine began", "theirs began", "mine ended"]);
    assert_eq!(locked(&told).last().map(String::as_str), Some("theirs ended"));
    Ok(())
}

#[test]
fn a_worker_takes_the_work_of_a_stage_before_shared_work() -> Tested {
    let held = held_back(Arc::new(Still::default()))?;
    let (told, blocked) = (Told::default(), Arc::new(Latch::default()));
    let staged = Arc::clone(&told);
    let step: Step<u64> = Box::new(move |_, _| locked(&staged).push("stage".to_owned()));
    let chain = held.pool.chain(vec![Spec { name: "staged", room: 2, by: By::Pool(step) }]);
    (0..2).for_each(|item| chain.feed(0, item, 1));
    let helpers = held.pool.spare();
    let stints = vec![waiting(&told, "mine", &blocked), telling(&told, "spare")];
    let sharing = std::thread::spawn(move || helpers.share(stints));
    until(|| locked(&told).len() == 1);
    start(&held)?;
    until(|| locked(&told).len() == 4);
    blocked.release();
    let ended = sharing.join().map_err(|_error| "the sharer unwound")?;
    held.pool.release(&chain)?;
    held.pool.close()?;
    assert_eq!(ended, Ok(()));
    assert_eq!(*locked(&told), ["mine began", "stage", "stage", "spare", "mine ended"]);
    Ok(())
}

#[test]
fn while_a_search_runs_no_worker_takes_shared_work() -> Tested {
    let clock = Arc::new(Counting::default());
    let held = held_back(Arc::<Counting>::clone(&clock))?;
    let (told, blocked, searching) = (Told::default(), Arc::new(Latch::default()), Arc::new(Latch::default()));
    let (asking, noting, search) = (Arc::clone(&held.pool), Arc::clone(&told), Arc::clone(&searching));
    let urgent = std::thread::spawn(move || {
        let job: Job<u64> = Box::new(move || {
            locked(&noting).push("search began".to_owned());
            search.closed_after(LONG);
            7
        });
        asking.urgent(Deadline::never(), vec![job])
    });
    until(|| locked(&told).len() == 1);
    let helpers = held.pool.spare();
    let stints = vec![waiting(&told, "mine", &blocked), telling(&told, "spare")];
    let sharing = std::thread::spawn(move || helpers.share(stints));
    until(|| locked(&told).len() == 2);
    let before = clock.reads();
    start(&held)?;
    until(|| clock.reads() > before);
    blocked.release();
    let ended = sharing.join().map_err(|_error| "the sharer unwound")?;
    searching.release();
    let found = urgent.join().map_err(|_error| "the search unwound")?;
    held.pool.close()?;
    assert_eq!((ended, found), (Ok(()), vec![Ok(7)]));
    assert_eq!(*locked(&told), ["search began", "mine began", "mine ended", "spare"]);
    Ok(())
}

#[test]
fn shared_work_that_breaks_is_reported_and_the_rest_is_still_done() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let told = Told::default();
    let helpers = pool.spare();
    let breaking: Stint = Box::new(|| std::panic::resume_unwind(Box::new("the stint broke")));
    let ended = helpers.share(vec![telling(&told, "a"), breaking, telling(&told, "b")]);
    let again = helpers.share(vec![telling(&told, "c")]);
    pool.close()?;
    assert_eq!(ended, Err(Unfinished { why: "the stint broke".to_owned() }));
    assert_eq!(again, Ok(()));
    let mut done = locked(&told).clone();
    done.sort_unstable();
    assert_eq!(done, ["a", "b", "c"]);
    Ok(())
}

#[test]
fn shared_work_a_closing_pool_drops_is_reported_as_not_done() -> Tested {
    let held = held_back(Arc::new(Still::default()))?;
    let (told, blocked) = (Told::default(), Arc::new(Latch::default()));
    let helpers = held.pool.spare();
    let stints = vec![waiting(&told, "mine", &blocked), telling(&told, "dropped")];
    let sharing = std::thread::spawn(move || helpers.share(stints));
    until(|| locked(&told).len() == 1);
    drop(locked(&held.worker).take());
    held.pool.close()?;
    blocked.release();
    let ended = sharing.join().map_err(|_error| "the sharer unwound")?;
    assert_eq!(ended, Err(Unfinished { why: "the pool closed before the work was done".to_owned() }));
    assert_eq!(*locked(&told), ["mine began", "mine ended"]);
    Ok(())
}

#[test]
fn a_thread_that_looked_for_work_as_a_request_began_takes_no_shared_work_before_the_request_has_ended() -> Tested {
    let clock = Arc::new(Still::default());
    let held = Arc::new(held_back(Arc::<Still>::clone(&clock))?);
    let chain = held.pool.chain(vec![Spec { name: "leased", room: 9, by: By::Lease }]);
    (1..=2).for_each(|item| chain.feed(0, item, 1));
    let (looking, look_on) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
    let (began, going) = (Arc::clone(&looking), Arc::clone(&look_on));
    let leasing = std::thread::spawn(move || {
        let fits = |_: &[Unit<u64>], _: &Unit<u64>| {
            began.release();
            going.closed_after(LONG)
        };
        chain.lease(0, SHORT, &fits).map(|lease| lease.units().len())
    });
    looking.closed_after(LONG);
    let told = Told::default();
    let (asking, telling_too, deadline) =
        (Arc::clone(&held), Arc::clone(&told), Deadline::within(clock.as_ref(), LONG));
    let first: Stint = Box::new(move || {
        let started = start(&asking).is_ok();
        Latch::default().closed_after(SHORT);
        let request: Job<()> = Box::new(move || {
            look_on.release();
            Latch::default().closed_after(SHORT);
            locked(&telling_too).push(format!("request ended, {started}"));
        });
        asking.pool.urgent(deadline, vec![request]).clear();
    });
    held.pool.spare().share(vec![first, telling(&told, "shared")])?;
    assert_eq!(*locked(&told), ["request ended, true", "shared"]);
    assert_eq!(leasing.join().ok(), Some(Some(1)));
    held.pool.close()?;
    Ok(())
}

struct Lingering {
    told: Told,
    dropping: Arc<Latch>,
}

impl Drop for Lingering {
    fn drop(&mut self) {
        self.dropping.release();
        Latch::default().closed_after(SHORT);
        locked(&self.told).push("let go".to_owned());
    }
}

#[test]
fn a_caller_whose_shared_work_is_dropped_returns_once_what_it_held_is_let_go() -> Tested {
    let pool = Arc::new(Pool::start(0, Arc::new(Still::default()))?);
    let (told, dropping) = (Told::default(), Arc::new(Latch::default()));
    let held = Lingering { told: Arc::clone(&told), dropping: Arc::clone(&dropping) };
    let (asking, running) = (Arc::clone(&pool), Arc::new(Mutex::new(None)));
    let noting = Arc::clone(&running);
    let mine: Stint = Box::new(move || {
        *locked(&noting) = spawned("sift-test-closer", move || drop(asking.close())).ok();
        dropping.closed_after(LONG);
    });
    let theirs: Stint = Box::new(move || drop(held));
    let ended = pool.spare().share(vec![mine, theirs]);
    locked(&told).push("returned".to_owned());
    assert_eq!(ended, Err(Unfinished { why: "the pool closed before the work was done".to_owned() }));
    let thread = locked(&running).take().ok_or("a thread that closes")?;
    thread.join().map_err(|_error| "the closing thread unwound")?;
    assert_eq!(*locked(&told), ["let go", "returned"]);
    Ok(())
}

#[test]
fn shared_work_wakes_a_resting_thread() -> Tested {
    let clock = Arc::new(Counting::default());
    let held = held_back(Arc::<Counting>::clone(&clock))?;
    let before = clock.reads();
    start(&held)?;
    until(|| clock.reads() >= before + 2);
    let (told, mine, theirs) = (Told::default(), Arc::new(Latch::default()), Arc::new(Latch::default()));
    let helpers = held.pool.spare();
    let stints = vec![waiting(&told, "mine", &mine), waiting(&told, "theirs", &theirs)];
    let sharing = std::thread::spawn(move || helpers.share(stints));
    until(|| locked(&told).len() == 2);
    assert_eq!(locked(&told).iter().filter(|word| word.ends_with("began")).count(), 2);
    mine.release();
    theirs.release();
    assert_eq!(sharing.join().map_err(|_error| "the sharer unwound")?, Ok(()));
    held.pool.close()?;
    Ok(())
}

struct Breaking;

impl Drop for Breaking {
    fn drop(&mut self) {
        std::panic::resume_unwind(Box::new("what the work held broke"));
    }
}

#[test]
fn shared_work_that_breaks_as_a_closing_pool_drops_it_is_reported_and_its_caller_returns() -> Tested {
    let pool = Arc::new(Pool::start(0, Arc::new(Still::default()))?);
    let (asking, held) = (Arc::clone(&pool), Breaking);
    let mine: Stint = Box::new(move || {
        let closed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| asking.close()));
        assert_eq!(closed.ok(), Some(Ok(())));
    });
    let theirs: Stint = Box::new(move || drop(held));
    assert_eq!(pool.spare().share(vec![mine, theirs]), Err(Unfinished { why: "what the work held broke".to_owned() }));
    Ok(())
}
