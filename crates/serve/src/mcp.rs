use std::io::{self, BufRead, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_sched::pool::spawned;

use crate::client::Caller;
use crate::json::rpc::{Incoming, answer, incoming, tool_answer};

const MOST_LINE: u64 = 8 << 20;
const MOST_FLIGHT: usize = 16;
const DRAIN: Duration = Duration::from_secs(60);

type Output = Arc<Mutex<Box<dyn Write + Send>>>;

#[derive(Default)]
struct Flight {
    count: Mutex<usize>,
    landed: Condvar,
}

pub fn served(caller: &Arc<Caller>, input: &mut dyn BufRead, output: Box<dyn Write + Send>) -> io::Result<()> {
    let output: Output = Arc::new(Mutex::new(output));
    let flight = Arc::new(Flight::default());
    while let Some(line) = next(input)? {
        match line.map(|text| incoming(&text)) {
            Err(reason) => written(&output, &answer(&Incoming::Garbled(reason)).unwrap_or_default())?,
            Ok(Incoming::Called(id, call)) => {
                let mut count = locked(&flight.count);
                if *count >= MOST_FLIGHT {
                    drop(count);
                    let busy = Err("too many calls at once: wait for an answer first".to_owned());
                    written(&output, &tool_answer(&id, busy))?;
                    continue;
                }
                *count += 1;
                drop(count);
                let (caller, output, landing) = (Arc::clone(caller), Arc::clone(&output), Landing(Arc::clone(&flight)));
                let started = spawned("sift-mcp-call", move || {
                    let answered = call.and_then(|call| caller.call(&call));
                    written(&output, &tool_answer(&id, answered)).ok();
                    drop(landing);
                });
                started?;
            }
            Ok(other) => {
                if let Some(reply) = answer(&other) {
                    written(&output, &reply)?;
                }
            }
        }
    }
    drop(awaited(&flight.landed, locked(&flight.count), DRAIN, |count| *count > 0));
    Ok(())
}

/// The next line that holds anything, or why it cannot be read; `None` at the end of the input.
fn next(input: &mut dyn BufRead) -> io::Result<Option<Result<String, String>>> {
    loop {
        let mut line = Vec::new();
        if input.take(MOST_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        if !line.ends_with(b"\n") && u64::try_from(line.len()).is_ok_and(|length| length >= MOST_LINE) {
            skipped(input)?;
            return Ok(Some(Err("the line is longer than 8 MiB".to_owned())));
        }
        let text = String::from_utf8_lossy(&line).trim().to_owned();
        if !text.is_empty() {
            return Ok(Some(Ok(text)));
        }
    }
}

fn skipped(input: &mut dyn BufRead) -> io::Result<()> {
    loop {
        let mut rest = Vec::new();
        if input.take(MOST_LINE).read_until(b'\n', &mut rest)? == 0 || rest.ends_with(b"\n") {
            return Ok(());
        }
    }
}

/// A call in flight: it lands when dropped, whether its thread ran to the end or never started.
struct Landing(Arc<Flight>);

impl Drop for Landing {
    fn drop(&mut self) {
        landed(&self.0);
    }
}

fn landed(flight: &Flight) {
    let mut count = locked(&flight.count);
    *count = count.saturating_sub(1);
    drop(count);
    flight.landed.notify_all();
}

fn written(output: &Output, line: &str) -> io::Result<()> {
    let mut output = locked(output);
    output.write_all(line.as_bytes())?;
    output.write_all(b"\n")?;
    output.flush()
}
