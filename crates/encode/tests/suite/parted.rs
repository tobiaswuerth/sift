use std::io;
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
#[cfg(windows)]
use std::os::windows::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_encode::worker::Worker;
use sift_encode::{Attended, Encoder, Urgency, Wires};
use sift_proto::ending::{STUCK_EXIT, UNLOADED_EXIT};
use sift_testkit::vouched;

use crate::scripted::{answer, shot};
use crate::{SILENT, Tested, finished, greeting_then, opened, patient, ready, said};

const FORSAKEN: &str = "the model worker ended itself, since its caller was gone or a run of the model was stuck: ask \
                        again, which starts it anew";
const UNLOADED: &str = "the model worker ended itself, since the model was not loaded in time: free the memory and the \
                        processor of the machine, or choose a smaller model";

#[cfg(windows)]
fn left_with(code: u8) -> ExitStatus {
    ExitStatus::from_raw(u32::from(code))
}

#[cfg(unix)]
fn left_with(code: u8) -> ExitStatus {
    ExitStatus::from_raw(i32::from(code) << 8)
}

struct Leaving {
    looks: usize,
    status: Option<ExitStatus>,
}

impl Attended for Leaving {
    fn kill(&mut self) -> io::Result<()> {
        self.status = self.status.or_else(|| Some(left_with(1)));
        Ok(())
    }

    fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        self.looks = self.looks.saturating_sub(1);
        Ok(if self.looks == 0 { self.status } else { None })
    }
}

struct Unsaid;

impl Attended for Unsaid {
    fn kill(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        Err(io::Error::other("no such process"))
    }
}

struct Counted {
    looks: Arc<AtomicUsize>,
}

impl Attended for Counted {
    fn kill(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        self.looks.fetch_add(1, Ordering::SeqCst);
        Ok(Some(left_with(0)))
    }
}

#[test]
fn nobody_asks_whether_a_worker_left_while_its_answers_come() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        for _ in 0..3 {
            let asked = shot(&mut talk)?;
            answer(&mut talk, &asked)?;
        }
        talk.drain()
    })?;
    let line = vouched::joined(&address)?;
    let wires = Wires { to: Box::new(line.clone()), from: Box::new(line.clone()) };
    let looks = Arc::new(AtomicUsize::new(0));
    let child = Counted { looks: Arc::clone(&looks) };
    let worker = Worker::attended(wires, Box::new(child), &package, &patient())?;
    for _ in 0..3 {
        assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk)?.len(), 1);
    }
    assert_eq!(looks.load(Ordering::SeqCst), 0);
    line.cut();
    drop(worker);
    finished(server)?;
    Ok(())
}

fn told(child: impl Attended + 'static) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.hear()?;
        Ok(Vec::new())
    })?;
    let line = vouched::joined(&address)?;
    let wires = Wires { to: Box::new(line.clone()), from: Box::new(line) };
    let worker = Worker::attended(wires, Box::new(child), &package, &patient())?;
    let told = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk));
    finished(server)?;
    Ok(told)
}

#[test]
fn a_worker_that_ended_itself_is_told_with_the_reason_its_exit_code_names() -> Tested {
    for (code, wanted) in [(STUCK_EXIT, FORSAKEN), (UNLOADED_EXIT, UNLOADED), (0, SILENT), (1, SILENT)] {
        assert_eq!(told(Leaving { looks: 3, status: Some(left_with(code)) })?.as_deref(), Some(wanted), "{code}");
    }
    Ok(())
}

#[test]
fn a_worker_that_closed_its_end_and_does_not_leave_is_told_as_silent() -> Tested {
    assert_eq!(told(Leaving { looks: 1, status: None })?.as_deref(), Some(SILENT));
    Ok(())
}

#[test]
fn a_worker_whose_end_the_system_does_not_tell_is_told_as_that() -> Tested {
    let wanted = "the model worker ended, and the system does not say how: no such process";
    assert_eq!(told(Unsaid)?.as_deref(), Some(wanted));
    Ok(())
}
