use std::io::{self, Write};
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

use sift_encode::worker::Worker;
use sift_encode::{Encoder, Running, Urgency};
use sift_testkit::worker::Serving;

use crate::{TOKEN, Tested, opened, said};

const ENDED: &str = "the model worker ended without an answer: run it by hand to see why";

struct Closing {
    inner: TcpStream,
    closed: bool,
}

impl Write for Closing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "the pipe is being closed"));
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()?;
        self.closed = true;
        Ok(())
    }
}

#[test]
fn a_send_that_fails_because_the_worker_closed_its_end_says_that_the_worker_ended() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = TcpStream::connect(&served.address)?;
    let control = stream.try_clone()?;
    let reading = stream.try_clone()?;
    let to = Box::new(Closing { inner: stream, closed: false });
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, Duration::from_millis(300))?;
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).ok_or("an error")?;
    assert_eq!(message, ENDED);
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ENDED));
    control.shutdown(Shutdown::Both)?;
    drop(worker);
    Ok(())
}
