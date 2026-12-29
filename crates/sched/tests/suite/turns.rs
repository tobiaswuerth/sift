use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment};
use sift_sched::chain::{By, Chain, Emit, Spec, Step, Stop, dry};
use sift_sched::pool::{Naps, Pool, Task, spawned};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LONG: Duration = Duration::from_secs(8);
const RESTING: Naps = Naps { idle: Duration::from_secs(60), patience: LONG };
const MANY: usize = 64;
const CASES: u64 = 60;
const HANDS: usize = 3;

struct Waiting {
    pool: Pool,
    tasks: Mutex<Vec<Task>>,
}

impl Waiting {
    fn of(threads: usize) -> std::io::Result<Self> {
        let tasks = Mutex::new(Vec::new());
        let keep = |_: String, task: Task| {
            locked(&tasks).push(task);
            Ok(())
        };
        let pool = Pool::paced(threads, Arc::new(Still::default()), RESTING, &keep)?;
        Ok(Self { pool, tasks })
    }

    fn run(&self, chains: &[Arc<Chain<usize>>]) -> Tested {
        let tasks = std::mem::take(&mut *locked(&self.tasks));
        let begun = tasks.into_iter().map(|task| spawned("sift-test-worker", task));
        let workers = begun.collect::<std::io::Result<Vec<_>>>()?;
        let dry = chains.iter().filter(|chain| chain.wait_dry(LONG)).count();
        self.pool.close()?;
        workers.into_iter().try_for_each(|worker| worker.join().map_err(|_error| "a worker unwound"))?;
        assert_eq!(dry, chains.len(), "every chain is worked off");
        Ok(())
    }
}

fn alone(step: Step<usize>) -> Vec<Spec<usize>> {
    vec![Spec { name: "only", room: 1, by: By::Pool(step) }]
}

fn fed(pool: &Pool, units: usize, step: Step<usize>) -> Arc<Chain<usize>> {
    let chain = pool.chain(alone(step));
    (0..units).for_each(|unit| chain.feed(0, unit, 1));
    chain
}

#[test]
fn a_chain_enrolled_beside_one_with_work_without_end_is_served_within_one_round() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let served: Arc<Mutex<Vec<&str>>> = Arc::default();
    let (reached, go_on) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
    let (log, reaching, going) = (Arc::clone(&served), Arc::clone(&reached), Arc::clone(&go_on));
    let endless = Box::new(move |unit: usize, emit: &mut Emit<usize>| {
        let mut told = locked(&log);
        let over = told.contains(&"later") || told.len() > MANY;
        told.push("endless");
        drop(told);
        if unit == 2 {
            reaching.release();
            going.closed_after(LONG);
        }
        if !over {
            emit.again(unit.saturating_add(1), 1);
        }
    });
    let first = fed(&pool, 1, endless);
    assert!(!reached.closed_after(LONG), "the first chain is not served");
    let telling = Arc::clone(&served);
    let later = fed(&pool, 1, Box::new(move |_, _| locked(&telling).push("later")));
    go_on.release();
    assert_eq!([&first, &later].map(|chain| chain.wait_dry(LONG)), [true, true]);
    assert_eq!(*locked(&served), ["endless", "endless", "endless", "endless", "later", "endless"]);
    pool.close()?;
    Ok(())
}

#[test]
fn one_thread_serves_the_chains_in_turn_and_passes_over_those_without_work() -> Tested {
    let waiting = Waiting::of(1)?;
    let served: Arc<Mutex<Vec<usize>>> = Arc::default();
    let chain = |(number, units): (usize, usize)| {
        let log = Arc::clone(&served);
        fed(&waiting.pool, units, Box::new(move |_, _| locked(&log).push(number)))
    };
    let chains: Vec<_> = [2, 0, 4, 1].into_iter().enumerate().map(chain).collect();
    waiting.run(&chains)?;
    assert_eq!(*locked(&served), [0, 2, 3, 0, 2, 2, 2]);
    Ok(())
}

type Event = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Struck {
    event: Mutex<Option<Event>>,
}

impl Clock for Struck {
    fn now(&self) -> Moment {
        let struck = locked(&self.event).take();
        if let Some(event) = struck {
            event();
        }
        Moment::default()
    }

    fn rest(&self, _span: Duration) {}
}

#[test]
fn a_chain_dismissed_as_a_thread_takes_its_unit_has_that_step_run_and_the_others_go_on() -> Tested {
    let clock = Arc::new(Struck::default());
    let task: Mutex<Option<Task>> = Mutex::new(None);
    let keep = |_: String, work: Task| {
        *locked(&task) = Some(work);
        Ok(())
    };
    let shared: Arc<dyn Clock> = Arc::<Struck>::clone(&clock);
    let pool = Arc::new(Pool::paced(1, shared, RESTING, &keep)?);
    let served: Arc<Mutex<Vec<&str>>> = Arc::default();
    let [first, second] = ["first", "second"].map(|name| {
        let log = Arc::clone(&served);
        fed(&pool, 2, Box::new(move |_, _| locked(&log).push(name)))
    });
    let (own, leaving) = (Arc::clone(&pool), Arc::clone(&first));
    *locked(&clock.event) = Some(Box::new(move || own.dismiss(&leaving)));
    let worker = spawned("sift-test-worker", locked(&task).take().ok_or("a stored task")?)?;
    until(|| dry(&second));
    assert_eq!(*locked(&served), ["first", "second", "second"]);
    assert_eq!((pool.release(&first), dry(&first)), (Ok(()), false));
    pool.close()?;
    worker.join().map_err(|_error| "the worker unwound")?;
    Ok(())
}

struct Rounds {
    hands: usize,
    left: usize,
    now: Vec<usize>,
    done: Vec<Vec<usize>>,
}

struct Abreast {
    rounds: Mutex<Rounds>,
    turned: Condvar,
}

impl Abreast {
    const fn of(hands: usize, left: usize) -> Self {
        let rounds = Mutex::new(Rounds { hands, left, now: Vec::new(), done: Vec::new() });
        Self { rounds, turned: Condvar::new() }
    }

    fn serve(&self, chain: usize) {
        let mut rounds = locked(&self.rounds);
        let round = rounds.done.len();
        rounds.now.push(chain);
        if rounds.now.len() == rounds.hands.min(rounds.left) {
            let now = std::mem::take(&mut rounds.now);
            rounds.left = rounds.left.saturating_sub(now.len());
            rounds.done.push(now);
            self.turned.notify_all();
        }
        drop(awaited(&self.turned, rounds, LONG, |rounds| rounds.done.len() == round));
    }
}

fn longest_wait(rounds: &[Vec<usize>], units: usize, chain: usize) -> usize {
    let served = rounds.iter().map(|round| round.iter().filter(|served| **served == chain).count());
    let (mut left, mut wait, mut longest) = (units, 0_usize, 0);
    for count in served {
        if left == 0 {
            break;
        }
        wait = if count == 0 { wait.saturating_add(1) } else { 0 };
        left = left.saturating_sub(count);
        longest = longest.max(wait);
    }
    longest
}

#[test]
fn no_chain_with_work_waits_for_more_than_one_round_of_the_others_however_many_threads_serve() -> Tested {
    let mut seeded = Seeded::new(61);
    for case in 0..CASES {
        let (chains, threads) = (1 + seeded.below(6), 1 + usize::try_from(seeded.below(4))?);
        let units: Vec<usize> =
            (0..chains).map(|_| usize::try_from(1 + seeded.below(12))).collect::<Result<Vec<_>, _>>()?;
        let total = units.iter().sum::<usize>();
        let abreast = Arc::new(Abreast::of(threads, total));
        let waiting = Waiting::of(threads)?;
        let enrol = |(number, count): (usize, &usize)| {
            let serving = Arc::clone(&abreast);
            fed(&waiting.pool, *count, Box::new(move |_, _| serving.serve(number)))
        };
        let lined: Vec<_> = units.iter().enumerate().map(enrol).collect();
        waiting.run(&lined)?;
        let rounds = locked(&abreast.rounds);
        assert_eq!(rounds.done.iter().map(Vec::len).sum::<usize>(), total, "case {case}: {units:?}");
        let waits = units.iter().enumerate().map(|(number, count)| longest_wait(&rounds.done, *count, number));
        let longest = waits.max().unwrap_or(0);
        assert!(longest < units.len(), "case {case}, {threads} threads: {longest} rounds waited of {:?}", rounds.done);
    }
    Ok(())
}

struct Unequal {
    threads: usize,
    long: usize,
    quick: usize,
}

fn most_in_long_steps(unequal: &Unequal) -> Result<usize, Box<dyn std::error::Error>> {
    let waiting = Waiting::of(unequal.threads)?;
    let (stuck, ending) = (Arc::new(AtomicUsize::new(0)), Arc::new(Latch::default()));
    let long = |_| {
        let (sticking, held) = (Arc::clone(&stuck), Arc::clone(&ending));
        let step = Box::new(move |_, _: &mut Emit<usize>| {
            sticking.fetch_add(1, Ordering::SeqCst);
            held.closed_after(LONG);
        });
        fed(&waiting.pool, MANY, step)
    };
    let mut chains: Vec<_> = (0..unequal.long).map(long).collect();
    let (seeing, most) = (Arc::clone(&stuck), Arc::new(AtomicUsize::new(0)));
    let (noting, over, threads) = (Arc::clone(&most), Arc::clone(&ending), unequal.threads);
    let (left, unstarted) = (AtomicUsize::new(unequal.quick), AtomicUsize::new(unequal.quick));
    let quick = Box::new(move |_, _: &mut Emit<usize>| {
        unstarted.fetch_sub(1, Ordering::SeqCst);
        let seen = seeing.load(Ordering::SeqCst);
        if unstarted.load(Ordering::SeqCst) >= threads {
            noting.fetch_max(seen, Ordering::SeqCst);
        }
        if left.fetch_sub(1, Ordering::SeqCst) == 1 {
            over.release();
        }
    });
    chains.push(fed(&waiting.pool, unequal.quick, quick));
    waiting.run(&chains)?;
    Ok(most.load(Ordering::SeqCst))
}

#[test]
fn a_chain_of_quick_steps_is_worked_off_while_the_steps_of_another_still_run() -> Tested {
    let most = most_in_long_steps(&Unequal { threads: 4, long: 1, quick: 200 })?;
    assert!(most <= 2, "{most} of 4 threads went to the long steps beside quick ones");
    Ok(())
}

#[test]
fn quick_steps_go_on_beside_any_chains_of_long_ones_while_there_is_a_thread_more_than_those() -> Tested {
    let mut seeded = Seeded::new(64);
    for case in 0..CASES {
        let long = 1 + usize::try_from(seeded.below(3))?;
        let threads = long + 1 + usize::try_from(seeded.below(4))?;
        let most = most_in_long_steps(&Unequal { threads, long, quick: MANY })?;
        assert!(most < threads, "case {case}: all {threads} threads went to the long steps of {long} chains");
        assert!(most <= long * threads.div_ceil(long + 1), "case {case}: {most} of {threads} for {long} chains");
    }
    Ok(())
}

#[derive(Default)]
struct Meeting {
    come: Mutex<usize>,
    changed: Condvar,
}

impl Meeting {
    fn met(&self) -> bool {
        let mut come = locked(&self.come);
        *come = come.saturating_add(1);
        self.changed.notify_all();
        *awaited(&self.changed, come, LONG, |come| *come < HANDS) >= HANDS
    }
}

fn come_and_go(pool: &Pool, chains: u64, searches: u64) {
    for _ in 0..chains {
        let passing = pool.chain(alone(Box::new(|_, _| {})));
        pool.dismiss(&passing);
    }
    for _ in 0..searches {
        assert_eq!(pool.urgent(vec![Box::new(|| 7)]), [Ok(7)]);
    }
}

#[test]
fn no_ready_step_waits_while_a_thread_is_free_though_chains_come_and_go() -> Tested {
    let staffing = |name: String, task: Task| spawned(&name, task).map(drop);
    let pool = Pool::paced(HANDS, Arc::new(Still::default()), RESTING, &staffing)?;
    let mut seeded = Seeded::new(62);
    for round in 0..400 {
        let (meeting, met) = (Arc::new(Meeting::default()), Arc::new(AtomicUsize::new(0)));
        let enrol = |_| {
            let (meeting, met) = (Arc::clone(&meeting), Arc::clone(&met));
            fed(
                &pool,
                0,
                Box::new(move |_, _| {
                    met.fetch_add(usize::from(meeting.met()), Ordering::SeqCst);
                }),
            )
        };
        let chains: Vec<_> = (0..=seeded.below(3)).map(enrol).collect();
        let places = (0..HANDS).map(|_| usize::try_from(seeded.below(3))).collect::<Result<Vec<_>, _>>()?;
        let (passing, searches) = (seeded.below(4), seeded.below(2));
        thread::scope(|scope| {
            scope.spawn(|| come_and_go(&pool, passing, searches));
            places.iter().filter_map(|place| chains.get(place % chains.len())).for_each(|chain| chain.feed(0, 1, 1));
        });
        assert_eq!(chains.iter().filter(|chain| chain.wait_dry(LONG)).count(), chains.len(), "round {round}");
        assert_eq!(met.load(Ordering::SeqCst), HANDS, "round {round}: a thread rested beside a ready step");
        chains.iter().try_for_each(|chain| pool.release(chain))?;
    }
    pool.close()?;
    Ok(())
}

fn driven(pool: &Pool, units: usize) -> bool {
    let done = Arc::new(AtomicUsize::new(0));
    let counting = Arc::clone(&done);
    let step = Box::new(move |_, _: &mut Emit<usize>| {
        counting.fetch_add(1, Ordering::SeqCst);
    });
    let chain = fed(pool, units, step);
    let dry = chain.wait_dry(LONG);
    dry && done.load(Ordering::SeqCst) == units || chain.stopped() == Some(Stop::Closed)
}

fn closing(pool: &Pool) -> bool {
    let probe = pool.chain(alone(Box::new(|_, _| {})));
    pool.dismiss(&probe);
    probe.stopped().is_some()
}

#[test]
fn every_chain_is_worked_off_or_stopped_by_a_close_that_meets_running_work_as_chains_come() -> Tested {
    for round in 0..CASES {
        let pool = Arc::new(Pool::start(2, Arc::new(Still::default()))?);
        let (begun, ended) = (Arc::new(Latch::default()), Arc::new(AtomicUsize::new(0)));
        let (beginning, ending, asked) = (Arc::clone(&begun), Arc::clone(&ended), Arc::downgrade(&pool));
        let step = Box::new(move |_, _: &mut Emit<usize>| {
            beginning.release();
            until(|| asked.upgrade().is_none_or(|own| closing(&own)));
            ending.fetch_add(1, Ordering::SeqCst);
        });
        let running = fed(&pool, 2, step);
        assert!(!begun.closed_after(LONG), "the step that the close is to meet has begun");
        let mut seeded = Seeded::new(round);
        let units: Vec<usize> = (0..HANDS).map(|_| usize::try_from(seeded.below(40))).collect::<Result<Vec<_>, _>>()?;
        let lost = AtomicUsize::new(0);
        let drive = |count: usize| {
            let unmet = (0..8).filter(|_| !driven(&pool, count)).count();
            lost.fetch_add(unmet, Ordering::SeqCst);
        };
        thread::scope(|scope| {
            for count in units {
                scope.spawn(move || drive(count));
            }
            pool.close()
        })?;
        assert_eq!(lost.into_inner(), 0, "round {round}: a chain is neither worked off nor stopped");
        assert_eq!(running.stopped(), Some(Stop::Closed), "round {round}");
        assert!((1..=2).contains(&ended.load(Ordering::SeqCst)), "round {round}: the close waited for the step");
    }
    Ok(())
}
