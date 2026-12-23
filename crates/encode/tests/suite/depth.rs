use std::net::{Shutdown, TcpStream};
use std::time::Duration;

use sift_encode::worker::Worker;
use sift_encode::{Encoder, MOST_BATCHES, Running, Submitted, Urgency};

use crate::scripted::{answer, shot};
use crate::written::{Recorder, Written};
use crate::{TOKEN, Talk, Tested, finished, greeting_then, marked, opened, patient, ready};

fn held_back(mut talk: Talk) -> Result<Vec<sift_proto::message::Message>, String> {
    let first = shot(&mut talk)?;
    let urgent = shot(&mut talk)?;
    let second = shot(&mut talk)?;
    if !urgent.call.urgent {
        return Err("a bulk call took the place of the urgent one".to_owned());
    }
    answer(&mut talk, &urgent)?;
    answer(&mut talk, &first)?;
    let third = shot(&mut talk)?;
    answer(&mut talk, &second)?;
    answer(&mut talk, &third)?;
    talk.drain()
}

fn own(pending: Submitted, id: u64, rows: &[Vec<u32>]) -> Tested {
    assert_eq!(pending.finish()?.concat(), marked(id, rows)?);
    Ok(())
}

#[test]
fn the_link_keeps_two_batches_at_the_worker_and_sends_an_urgent_call_at_once() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), held_back)?;
    let stream = TcpStream::connect(&address)?;
    let (control, reading) = (stream.try_clone()?, stream.try_clone()?);
    let written = Written::holding(2);
    let to = Box::new(Recorder::new(stream, &written));
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, &patient())?;
    let [one, two, three, four]: [Vec<Vec<u32>>; 4] = [vec![vec![10]], vec![vec![20]], vec![vec![30]], vec![vec![40]]];
    let first = worker.submit(one.clone(), Urgency::Bulk)?;
    assert!(written.held());
    let second = worker.submit(two.clone(), Urgency::Bulk)?;
    let third = worker.submit(three.clone(), Urgency::Bulk)?;
    let urgent = worker.submit(four.clone(), Urgency::Within(Duration::from_secs(10)))?;
    written.release();
    own(urgent, 4, &four)?;
    own(first, 1, &one)?;
    own(second, 2, &two)?;
    own(third, 3, &three)?;
    assert_eq!(worker.broken(), None);
    control.shutdown(Shutdown::Both)?;
    drop(worker);
    finished(server)?;
    let calls = written.calls();
    assert_eq!(calls.get(..4), Some([vec![0], vec![1], vec![4, 2], vec![3]].as_slice()));
    let bulk_before_an_answer = calls.iter().take(3).flatten().filter(|id| (1..=3).contains(*id)).count();
    assert_eq!(bulk_before_an_answer, MOST_BATCHES);
    Ok(())
}
