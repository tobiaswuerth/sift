use std::io;
use std::net::{Shutdown, TcpStream};

use sift_encode::worker::Worker;
use sift_encode::{Encoder, Running, Urgency};
use sift_testkit::worker::Serving;

use crate::written::Cut;
use crate::{TOKEN, Tested, opened, patient, said};

const ENDED: &str = "the model worker ended without an answer: run it by hand to see why";

#[test]
fn a_send_that_fails_because_the_worker_closed_its_end_says_that_the_worker_ended() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = TcpStream::connect(&served.address)?;
    let control = stream.try_clone()?;
    let reading = stream.try_clone()?;
    let to = Box::new(Cut::after_greeting(stream, io::ErrorKind::BrokenPipe, "the pipe is being closed")?);
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, &patient())?;
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).ok_or("an error")?;
    assert_eq!(message, ENDED);
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ENDED));
    control.shutdown(Shutdown::Both)?;
    drop(worker);
    Ok(())
}
