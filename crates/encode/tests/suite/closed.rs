use std::io::{self, Cursor, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Mutex, mpsc};

use sift_core::held::locked;
use sift_encode::worker::Worker;
use sift_encode::{Encoder, Running, Urgency};
use sift_proto::message::Message;
use sift_proto::stream::send;
use sift_testkit::worker::Serving;

use crate::written::Cut;
use crate::{PATIENCE, TOKEN, Tested, opened, patient, said};

const ENDED: &str = "the model worker ended without an answer: run it by hand to see why";

struct Told {
    said: Mutex<mpsc::Receiver<Vec<u8>>>,
    rest: Cursor<Vec<u8>>,
}

impl Read for Told {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let more = locked(&self.said).recv_timeout(PATIENCE);
        if let Ok(more) = more {
            self.rest = Cursor::new(more);
        }
        self.rest.read(buf)
    }
}

struct Closed {
    telling: Option<mpsc::Sender<Vec<u8>>>,
    reason: Vec<u8>,
}

impl Write for Closed {
    fn write(&mut self, _from: &[u8]) -> io::Result<usize> {
        let (telling, reason) = (self.telling.take(), std::mem::take(&mut self.reason));
        drop(std::thread::spawn(move || telling.map(|telling| telling.send(reason))));
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_worker_that_ended_before_the_greeting_reached_it_is_quoted_with_the_reason_it_left() -> Tested {
    let (_folder, package) = opened(None)?;
    let mut reason = Vec::new();
    send(&mut reason, &Message::Failed { id: 0, reason: "the runtime library is missing".to_owned() })?;
    let (telling, said) = mpsc::channel();
    let from = Told { said: Mutex::new(said), rest: Cursor::default() };
    let to = Closed { telling: Some(telling), reason };
    let refused = Worker::paired(Box::new(to), Box::new(from), &package, TOKEN, &patient()).err().ok_or("an error")?;
    assert_eq!(refused.to_string(), "the runtime library is missing");
    Ok(())
}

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
