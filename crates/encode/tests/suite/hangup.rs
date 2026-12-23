use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_encode::worker::Worker;
use sift_model::package::Package;
use sift_proto::message::Message;

use crate::{TOKEN, Talk, Tested, finished, greeting_then, joined, opened, patient, ready};

#[test]
fn dropping_a_paired_worker_says_bye_before_the_link_ends() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        while let Some(message) = talk.hear()? {
            if message == Message::Bye {
                break;
            }
        }
        Ok(talk.seen)
    })?;
    let stream = TcpStream::connect(&address)?;
    let reading = stream.try_clone()?;
    drop(Worker::paired(Box::new(stream), Box::new(reading), &package, TOKEN, &patient())?);
    assert_eq!(finished(server)?.last(), Some(&Message::Bye));
    Ok(())
}

fn cycle(package: &Package) -> Result<(), String> {
    let (address, server) = greeting_then(ready(package), Talk::drain).map_err(|error| error.to_string())?;
    drop(joined(&address, package)?);
    finished(server).map_err(|error| error.to_string())?;
    Ok(())
}

fn rounds(package: &Package, completed: &AtomicUsize) -> Result<(), String> {
    for _ in 0..16 {
        cycle(package)?;
        completed.fetch_add(1, Ordering::SeqCst);
    }
    Ok(())
}

#[test]
fn dropping_a_joined_worker_hangs_the_link_up_at_once_for_every_connection() -> Tested {
    let (_folder, package) = opened(None)?;
    let completed = AtomicUsize::new(0);
    let outcomes: Vec<Result<(), String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..32).map(|_| scope.spawn(|| rounds(&package, &completed))).collect();
        handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(outcome) => outcome,
                Err(_panicked) => Err("a caller panicked".to_owned()),
            })
            .collect()
    });
    for outcome in outcomes {
        outcome?;
    }
    assert_eq!(completed.load(Ordering::SeqCst), 512);
    Ok(())
}
