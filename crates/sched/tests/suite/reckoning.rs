use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::{Stint, Unfinished};
use sift_sched::chain::{By, Chain, Emit, Spec, Step, Tally};
use sift_sched::pool::{Job, Lost, Pool, Stuck, Task, Unended, spawned, threads};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;

use crate::watching::{Watching, taken, taking, waiting};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MILLI: Duration = Duration::from_millis(1);
const HOUR: Duration = Duration::from_secs(3_600);

struct Living {
    ending: Arc<Latch>,
    asked: std::thread::JoinHandle<Vec<Result<bool, Lost>>>,
}

impl Living {
    fn on(pool: &Arc<Pool>) -> Self {
        let (began, ending) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
        let (asking, beginning, held) = (Arc::clone(pool), Arc::clone(&began), Arc::clone(&ending));
        let asked = std::thread::spawn(move || {
            let job: Job<bool> = Box::new(move || {
                beginning.release();
                held.closed_after(HOUR)
            });
            asking.urgent(vec![job])
        });
        began.closed_after(HOUR);
        Self { ending, asked }
    }

    fn end(self) {
        self.ending.release();
        assert_eq!(self.asked.join().ok(), Some(vec![Ok(false)]));
    }
}

fn leased(pool: &Pool, rooms: &[u64]) -> Arc<Chain<u64>> {
    pool.chain(rooms.iter().map(|room| Spec { name: "leased", room: *room, by: By::Lease }).collect())
}

fn units(chain: &Chain<u64>) -> Vec<u64> {
    chain.report().iter().map(|stage| stage.tally.units).collect()
}

#[test]
fn a_taker_that_waited_as_a_request_began_takes_nothing_beside_it() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Arc::new(Pool::start(0, Arc::<Watching>::clone(&clock))?);
    let chain = leased(&pool, &[100, 100]);
    let taker = taking(&clock, &chain, HOUR);
    let request = Living::on(&pool);
    clock.looks_again(&taker, || chain.feed(0, 8, 1));
    clock.advance(HOUR);
    chain.feed(1, 5, 1);
    assert_eq!(taker.join().ok(), Some(None));
    request.end();
    assert_eq!(taken(&chain, 0, MILLI), Some(vec![8]));
    Ok(())
}

#[test]
fn a_taker_that_began_to_wait_beside_a_request_takes_what_comes_once_it_has_ended() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Arc::new(Pool::start(0, Arc::<Watching>::clone(&clock))?);
    let chain = leased(&pool, &[100]);
    let request = Living::on(&pool);
    let taker = taking(&clock, &chain, HOUR);
    request.end();
    chain.feed(0, 8, 1);
    assert_eq!(taker.join().ok(), Some(Some(vec![8])));
    Ok(())
}

#[test]
fn a_taker_waits_on_when_what_woke_it_brought_nothing_for_it() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Pool::start(0, Arc::<Watching>::clone(&clock))?;
    let chain = leased(&pool, &[100, 100]);
    let taker = taking(&clock, &chain, HOUR);
    clock.looks_again(&taker, || chain.feed(1, 5, 1));
    chain.feed(0, 8, 1);
    assert_eq!(taker.join().ok(), Some(Some(vec![8])));
    Ok(())
}

#[test]
fn the_end_of_the_last_request_wakes_a_taker_for_what_was_there_all_along() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Arc::new(Pool::start(0, Arc::<Watching>::clone(&clock))?);
    let chain = leased(&pool, &[100, 100]);
    chain.feed(0, 8, 1);
    let [first, second] = [Living::on(&pool), Living::on(&pool)];
    let taker = taking(&clock, &chain, HOUR);
    first.end();
    clock.looks_again(&taker, || chain.feed(1, 5, 1));
    second.end();
    assert_eq!(taker.join().ok(), Some(Some(vec![8])));
    Ok(())
}

#[test]
fn a_unit_that_comes_back_alone_stands_before_all_that_waited_behind_it() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = leased(&pool, &[100]);
    (1..=4).for_each(|item| chain.feed(0, item, 1));
    drop(chain.lease(0, MILLI, &|_, _| false).ok_or("a lease")?);
    assert_eq!(taken(&chain, 0, MILLI), Some(vec![1, 2, 3, 4]));
    Ok(())
}

#[test]
fn units_dropped_by_a_halt_are_not_counted_as_done() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = leased(&pool, &[100, 100]);
    chain.feed(0, 1, 1);
    assert_eq!(taken(&chain, 0, MILLI), Some(vec![1]));
    (0..2).for_each(|place| chain.feed(place, 2, 1));
    chain.halt();
    assert_eq!(units(&chain), [1, 0]);
    Ok(())
}

#[test]
fn a_stage_whose_weights_pass_every_number_is_still_full() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = leased(&pool, &[100, 100]);
    chain.feed(0, 1, 1);
    (0..2).for_each(|item| chain.feed(1, item, 1 << 63));
    assert_eq!(taken(&chain, 0, MILLI), None);
    assert_eq!(taken(&chain, 1, MILLI), Some(vec![0, 1]));
    assert_eq!(taken(&chain, 0, MILLI), Some(vec![1]));
    Ok(())
}

#[test]
fn a_chain_reckons_its_time_from_when_it_was_made_and_begins_starved() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(0, Arc::<Still>::clone(&clock))?;
    clock.advance(MILLI * 5);
    let chain = leased(&pool, &[100]);
    let tally = || chain.report().first().map(|stage| stage.tally);
    assert_eq!(tally(), Some(Tally::default()));
    clock.advance(MILLI);
    assert_eq!(tally(), Some(Tally { starved: MILLI, ..Tally::default() }));
    Ok(())
}

#[test]
fn a_step_that_asks_for_more_and_then_breaks_is_not_run_again_and_the_first_reason_stands() -> Tested {
    let pool = Pool::start(2, Arc::new(Still::default()))?;
    let (ran, whole) = (Arc::new(Mutex::new(Vec::new())), Arc::new(OnceLock::<Weak<Chain<u64>>>::new()));
    let (noting, known) = (Arc::clone(&ran), Arc::clone(&whole));
    let breaking: Step<u64> = Box::new(move |item, emit: &mut Emit<u64>| {
        locked(&noting).push(item);
        emit.again(9, 1);
        until(|| locked(&noting).len() == 2);
        until(|| item == 1 || known.get().and_then(Weak::upgrade).is_some_and(|chain| chain.broken().is_some()));
        std::panic::resume_unwind(Box::new(format!("broke at {item}")));
    });
    let chain = pool.chain(vec![Spec { name: "breaking", room: 9, by: By::Pool(breaking) }]);
    assert_eq!(whole.set(Arc::downgrade(&chain)).ok(), Some(()));
    (1..=2).for_each(|item| chain.feed(0, item, 1));
    until(|| chain.wait_dry(MILLI));
    let mut items = locked(&ran).clone();
    items.sort_unstable();
    assert_eq!((items, chain.broken()), (vec![1, 2], Some("broke at 1".to_owned())));
    pool.close()?;
    Ok(())
}

#[test]
fn of_two_chains_the_one_released_is_served_no_more_and_the_other_goes_on() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let served: Arc<Mutex<Vec<&str>>> = Arc::default();
    let [first, second] = ["first", "second"].map(|name| {
        let served = Arc::clone(&served);
        pool.chain(vec![Spec { name, room: 9, by: By::Pool(Box::new(move |_: u64, _| locked(&served).push(name))) }])
    });
    pool.release(&second)?;
    second.feed(0, 1, 1);
    first.feed(0, 1, 1);
    until(|| first.wait_dry(MILLI));
    assert_eq!((locked(&served).clone(), second.wait_dry(MILLI)), (vec!["first"], false));
    pool.close()?;
    Ok(())
}

#[test]
fn a_thread_takes_the_job_of_the_request_that_came_first_and_of_one_request_the_first() -> Tested {
    let stored: Mutex<Option<Task>> = Mutex::new(None);
    let clock = Arc::new(Still::default());
    let keep = |_: String, work: Task| {
        *locked(&stored) = Some(work);
        Ok(())
    };
    let pool = Arc::new(Pool::staffed(1, Arc::<Still>::clone(&clock), &keep)?);
    let (told, held) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Latch::default()));
    let asking = |name: &'static str| {
        let pool = Arc::clone(&pool);
        let (blocking, waiting) = (Arc::clone(&told), Arc::clone(&held));
        let own: Job<()> = Box::new(move || {
            locked(&blocking).push(format!("{name} waits"));
            waiting.closed_after(HOUR);
        });
        let further = ["one", "two"].map(|part| {
            let told = Arc::clone(&told);
            let job: Job<()> = Box::new(move || locked(&told).push(format!("{name} {part}")));
            job
        });
        std::thread::spawn(move || pool.urgent(std::iter::once(own).chain(further).collect()))
    };
    let first = asking("first");
    until(|| locked(&told).len() == 1);
    let second = asking("second");
    until(|| locked(&told).len() == 2);
    let worker = spawned("sift-test-worker", locked(&stored).take().ok_or("a stored task")?)?;
    until(|| locked(&told).len() == 6);
    held.release();
    assert_eq!(first.join().ok(), Some(vec![Ok(()); 3]));
    assert_eq!(second.join().ok(), Some(vec![Ok(()); 3]));
    assert_eq!(*locked(&told), ["first waits", "second waits", "first one", "first two", "second one", "second two"]);
    pool.close()?;
    worker.join().map_err(|_error| "the worker unwound")?;
    Ok(())
}

#[test]
fn of_shared_work_that_breaks_twice_the_first_reason_is_told() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let breaking = |why: &'static str| -> Stint { Box::new(move || std::panic::resume_unwind(Box::new(why))) };
    let ended = pool.spare().share(vec![breaking("the first"), breaking("the second")]);
    assert_eq!(ended, Err(Unfinished { why: "the first".to_owned() }));
    Ok(())
}

#[test]
fn a_pool_tells_its_threads_and_what_did_not_end_in_whole_sentences() -> Tested {
    let pool = Pool::start(2, Arc::new(Still::default()))?;
    assert_eq!(threads(&pool), 2);
    pool.close()?;
    let stuck = Stuck { names: vec!["one".to_owned(), "two".to_owned()] };
    assert_eq!(stuck.to_string(), "the worker threads did not end in time: one, two");
    let unended = Unended { after: Duration::from_millis(5) };
    assert_eq!(unended.to_string(), "a step of the work still ran 5ms after it was to end");
    Ok(())
}

#[test]
fn a_halt_that_comes_while_the_chain_is_waited_for_ends_the_wait() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Pool::start(0, Arc::<Watching>::clone(&clock))?;
    let chain = leased(&pool, &[100]);
    chain.feed(0, 1, 1);
    let halting = Arc::clone(&chain);
    let waiter = waiting(&clock, move || halting.wait_dry(HOUR));
    chain.halt();
    assert_eq!(waiter.join().ok(), Some(true));
    Ok(())
}
