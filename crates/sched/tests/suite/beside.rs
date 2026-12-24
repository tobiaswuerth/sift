use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use sift_sched::pool::{Alongside, Lost, alongside};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn work_alongside_runs_on_other_threads_while_the_caller_goes_on() -> Tested {
    let (sender, receiver) = std::sync::mpsc::channel();
    let jobs: Vec<_> = (0..3)
        .map(|number| {
            let sender = Sender::clone(&sender);
            move || {
                sender.send(std::thread::current().id()).ok();
                number * 2
            }
        })
        .collect();
    let Alongside { jobs: done, main: others } = alongside("sift-beside", jobs, |_refused| {
        (0..3).map(|_| receiver.recv_timeout(Duration::from_secs(5))).collect::<Result<Vec<_>, _>>()
    });
    assert_eq!(done, [Ok(0), Ok(2), Ok(4)]);
    assert!(others?.iter().all(|other| *other != std::thread::current().id()));
    Ok(())
}

#[test]
fn work_that_gets_no_thread_is_lost_with_the_reason_and_the_caller_knows_it_before_it_goes_on() {
    let ran = AtomicU64::new(0);
    let jobs: Vec<_> = (0..2).map(|_| || ran.fetch_add(1, Ordering::SeqCst)).collect();
    let Alongside { jobs: done, main: told } = alongside("a\0name", jobs, |refused| refused.map(ToString::to_string));
    let lost = Lost::Broke("no thread could be started for it: a thread name cannot hold a null byte".to_owned());
    assert_eq!((done, told), (vec![Err(lost.clone()), Err(lost.clone())], Some(lost.to_string())));
    assert_eq!(ran.load(Ordering::SeqCst), 0);
}

#[test]
fn work_alongside_carries_the_name_it_is_given_and_nothing_is_refused() {
    let name = || std::thread::current().name().map(str::to_owned);
    let Alongside { jobs: done, main: refused } =
        alongside("sift-beside", vec![name], |refused| refused.map(ToString::to_string));
    assert_eq!((done, refused), (vec![Ok(Some("sift-beside".to_owned()))], None));
}

#[test]
fn a_job_that_panics_says_why_in_its_slot_and_the_others_answer() {
    let jobs: Vec<Box<dyn FnOnce() -> u8 + Send>> =
        vec![Box::new(|| 1), Box::new(|| std::panic::resume_unwind(Box::new("a job failed"))), Box::new(|| 3)];
    let Alongside { jobs: done, main: kept } = alongside("sift-beside", jobs, |_refused| "main");
    assert_eq!((done, kept), (vec![Ok(1), Err(Lost::Broke("a job failed".to_owned())), Ok(3)], "main"));
}
