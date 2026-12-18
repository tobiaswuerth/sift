use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_sched::chain::{By, Emit, Run, Spec, Tally};
use sift_sched::pool::{Job, Pool, alongside, cores, rested, spawned};
use sift_store::disk::SystemClock;
use sift_testkit::clock::{Still, until};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MILLI: Duration = Duration::from_millis(1);

#[test]
fn urgent_jobs_answer_in_the_order_given() -> Tested {
    let clock = Arc::new(SystemClock::default());
    let pool = Pool::start(3, clock.clone())?;
    let squared = |number: u64| -> Job<u64> { Box::new(move || number * number) };
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(20));
    let done = pool.urgent(deadline, (0..40).map(squared).collect());
    assert_eq!(done, (0..40_u64).map(|number| Some(number * number)).collect::<Vec<_>>());
    assert_eq!(pool.urgent::<u64>(deadline, Vec::new()).len(), 0);
    assert!(cores() >= 1);
    Ok(())
}

#[test]
fn a_job_not_started_by_the_deadline_is_left_out() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(1, clock.clone())?;
    let deadline = Deadline::within(clock.as_ref(), Duration::from_millis(100));
    let started = Arc::new(AtomicU64::new(0));
    let waiting = |number: u64| -> Job<u64> {
        let (started, clock) = (Arc::clone(&started), Arc::clone(&clock));
        Box::new(move || {
            started.fetch_add(1, Ordering::SeqCst);
            until(|| deadline.passed(clock.as_ref()));
            number
        })
    };
    let jobs = (0..3).map(waiting).collect();
    let (seen, time) = (Arc::clone(&started), Arc::clone(&clock));
    let late = std::thread::spawn(move || {
        until(|| seen.load(Ordering::SeqCst) == 2);
        time.advance(Duration::from_secs(1));
    });
    let done = pool.urgent(deadline, jobs);
    assert_eq!(done.get(2), Some(&None));
    assert!(done.first() == Some(&Some(0)) || done.get(1) == Some(&Some(1)));
    assert!(done.iter().zip(0..).all(|(slot, number)| slot.is_none_or(|value| value == number)));
    assert!(late.join().is_ok());
    let later = Deadline::within(clock.as_ref(), Duration::from_secs(3600));
    let after: Job<u64> = Box::new(|| 7);
    assert_eq!(pool.urgent(later, vec![after]), [Some(7)]);
    assert_eq!(started.load(Ordering::SeqCst), 2);
    Ok(())
}

fn gated(go: &Arc<AtomicBool>, run: impl Fn(u64, &mut Emit<u64>) + Send + Sync + 'static) -> Run<u64> {
    let go = Arc::clone(go);
    Box::new(move |item, emit| {
        until(|| go.load(Ordering::SeqCst));
        run(item, emit);
    })
}

#[test]
fn a_chain_reports_where_each_stage_was_busy_starved_and_blocked() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(1, clock.clone())?;
    let go = Arc::new(AtomicBool::new(false));
    let collected = Arc::new(Mutex::new(Vec::new()));
    let (spread, tick) = (Arc::clone(&clock), Arc::clone(&clock));
    let sink = Arc::clone(&collected);
    let chain = pool.chain(vec![
        Spec {
            name: "spread",
            room: 100,
            by: By::Pool(gated(&go, move |item, emit| {
                spread.advance(MILLI);
                (0..3).for_each(|part| emit.on(item * 10 + part, 1));
            })),
        },
        Spec {
            name: "collect",
            room: 2,
            by: By::Pool(Box::new(move |item, emit| {
                tick.advance(MILLI);
                emit.on(item, 1);
                locked(&sink).push(item);
            })),
        },
    ]);
    chain.feed(0, 1, 1);
    chain.feed(0, 2, 1);
    chain.feed(9, 3, 1);
    assert!(!chain.wait_dry(MILLI));
    go.store(true, Ordering::SeqCst);
    until(|| chain.wait_dry(MILLI));
    assert_eq!(*locked(&collected), [10, 11, 12, 20, 21, 22]);
    let report = chain.report();
    let milli = Duration::from_millis;
    let spread =
        Tally { units: 2, work: milli(2), busy: milli(2), ready: milli(2), starved: milli(3), blocked: milli(1) };
    let collect =
        Tally { units: 6, work: milli(6), busy: milli(6), ready: milli(0), starved: milli(2), blocked: milli(0) };
    assert_eq!(
        report.iter().map(|stage| (stage.name, stage.tally)).collect::<Vec<_>>(),
        [("spread", spread), ("collect", collect)]
    );
    Ok(())
}

#[test]
fn a_unit_may_queue_more_for_its_own_stage_and_is_told_when_that_is_crowded() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(1, clock.clone())?;
    let go = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let chain = pool.chain(vec![Spec {
        name: "count down",
        room: 2,
        by: By::Pool(gated(&go, move |item, emit| {
            locked(&log).push((item, emit.crowded()));
            if item > 0 {
                emit.again(item - 1, 1);
            }
        })),
    }]);
    let (held, release) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (taken, freed) = (Arc::clone(&held), Arc::clone(&release));
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(3600));
    let occupy = || {
        let job: Job<()> = Box::new(move || {
            taken.store(true, Ordering::SeqCst);
            until(|| freed.load(Ordering::SeqCst));
        });
        pool.urgent(deadline, vec![job])
    };
    let (_, ()) = alongside(vec![occupy], || {
        until(|| held.load(Ordering::SeqCst));
        (0..3).for_each(|_| chain.feed(0, 1, 1));
        go.store(true, Ordering::SeqCst);
        release.store(true, Ordering::SeqCst);
    });
    until(|| chain.wait_dry(MILLI));
    assert_eq!(*locked(&seen), [(1, true), (1, true), (1, true), (0, true), (0, true), (0, false)]);
    pool.release(&chain);
    chain.feed(0, 5, 1);
    assert!(!chain.wait_dry(Duration::from_millis(30)));
    assert_eq!(locked(&seen).len(), 6);
    Ok(())
}

#[test]
fn bulk_work_waits_while_a_request_lives() -> Tested {
    let clock = Arc::new(SystemClock::default());
    let pool = Arc::new(Pool::start(2, clock.clone())?);
    let done = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&done);
    let run = Box::new(move |_: u64, _: &mut Emit<u64>| {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let chain = pool.chain(vec![Spec { name: "bulk", room: 100, by: By::Pool(run) }]);
    let (started, release) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (began, freed, asking) = (Arc::clone(&started), Arc::clone(&release), Arc::clone(&pool));
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(20));
    let request = std::thread::spawn(move || {
        let job: Job<u64> = Box::new(move || {
            began.store(true, Ordering::SeqCst);
            until(|| freed.load(Ordering::SeqCst));
            1
        });
        asking.urgent(deadline, vec![job])
    });
    until(|| started.load(Ordering::SeqCst));
    (0..5).for_each(|item| chain.feed(0, item, 1));
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(done.load(Ordering::SeqCst), 0);
    release.store(true, Ordering::SeqCst);
    assert_eq!(request.join().ok(), Some(vec![Some(1)]));
    until(|| chain.wait_dry(MILLI));
    assert_eq!(done.load(Ordering::SeqCst), 5);
    assert!(clock.now().nanos() > 0);
    Ok(())
}

#[test]
fn work_alongside_runs_on_other_threads_while_the_caller_goes_on() -> Tested {
    let (sender, receiver) = std::sync::mpsc::channel();
    let jobs: Vec<_> = (0..3)
        .map(|number| {
            let sender = sender.clone();
            move || {
                sender.send(std::thread::current().id()).ok();
                number * 2
            }
        })
        .collect();
    let (done, others) = alongside(jobs, || {
        (0..3).map(|_| receiver.recv_timeout(Duration::from_secs(5))).collect::<Result<Vec<_>, _>>()
    });
    assert_eq!(done, [Some(0), Some(2), Some(4)]);
    assert!(others?.iter().all(|other| *other != std::thread::current().id()));
    Ok(())
}

#[test]
fn a_spawned_thread_carries_its_name() -> Tested {
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = spawned("sift-named", move || {
        sender.send(std::thread::current().name().map(str::to_owned)).ok();
    })?;
    handle.join().map_err(|_| "the thread panicked")?;
    assert_eq!(receiver.recv_timeout(Duration::from_secs(5))?, Some("sift-named".to_owned()));
    Ok(())
}

#[test]
fn work_alongside_with_no_jobs_runs_only_the_caller() {
    let jobs: Vec<Box<dyn FnOnce() -> u8 + Send>> = Vec::new();
    let (done, kept) = alongside(jobs, || 7);
    assert_eq!((done, kept), (Vec::new(), 7));
}

#[test]
fn a_job_that_panics_leaves_its_slot_empty_and_the_others_answer() {
    let jobs: Vec<Box<dyn FnOnce() -> u8 + Send>> =
        vec![Box::new(|| 1), Box::new(|| std::panic::resume_unwind(Box::new("a job failed"))), Box::new(|| 3)];
    let (done, kept) = alongside(jobs, || "main");
    assert_eq!((done, kept), (vec![Some(1), None, Some(3)], "main"));
}

#[test]
fn resting_for_no_time_returns() {
    rested(Duration::ZERO);
}

#[test]
fn a_stage_that_unwinds_halts_its_chain_with_why_and_the_pool_serves_on() -> Tested {
    let clock = Arc::new(SystemClock::default());
    let pool = Pool::start(1, clock.clone())?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let run: Run<u64> = Box::new(move |item, _| {
        if item == 3 {
            std::panic::resume_unwind(Box::new("stage three broke"));
        }
        locked(&sink).push(item);
    });
    let chain = pool.chain(vec![Spec { name: "only", room: 1, by: By::Pool(run) }]);
    for item in 1..=6 {
        chain.feed(0, item, 1);
    }
    until(|| chain.wait_dry(MILLI));
    assert_eq!(chain.broken().as_deref(), Some("stage three broke"));
    assert!(locked(&seen).iter().all(|item| *item < 3), "nothing after the break is run: {:?}", locked(&seen));
    pool.release(&chain);
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(20));
    let unwinding: Job<u64> = Box::new(|| std::panic::resume_unwind(Box::new(String::from("job broke"))));
    let answered = pool.urgent(deadline, vec![unwinding, Box::new(|| 7)]);
    assert_eq!(answered, [None, Some(7)], "the one thread outlives a job that unwinds");
    let mute: Run<u64> = Box::new(|_, _| std::panic::resume_unwind(Box::new(7_u32)));
    let silent = pool.chain(vec![Spec { name: "mute", room: 1, by: By::Pool(mute) }]);
    silent.feed(0, 1, 1);
    until(|| silent.wait_dry(MILLI));
    assert_eq!(silent.broken().as_deref(), Some("it gave no reason"));
    pool.release(&silent);
    Ok(())
}
