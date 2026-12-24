use std::io::{self, BufRead, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::spanned;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_sched::pool::spawned;

use crate::client::Caller;
use crate::wire::rpc::{Id, Incoming, answer, incoming, tool_answer};

const MOST_LINE: u64 = 8 << 20;
const MOST_FLIGHT: usize = 16;
pub const MCP_DRAIN: Duration = Duration::from_secs(60);
const TOO_MANY_CALLS: &str = "too many calls at once: wait for an answer first";
const OVERLONG: &str = "the line is longer than 8 MiB";

type Output = Arc<Mutex<Box<dyn Write + Send>>>;

#[derive(Default)]
struct Flight {
    count: Mutex<usize>,
    landed: Condvar,
    broken: Mutex<Option<io::Error>>,
}

impl Flight {
    fn admitted(&self) -> bool {
        let mut count = locked(&self.count);
        if *count >= MOST_FLIGHT {
            return false;
        }
        *count = count.saturating_add(1);
        true
    }

    fn broke(&self) -> Option<io::Error> {
        locked(&self.broken).take()
    }
}

pub fn serve(
    caller: &Arc<Caller>,
    input: &mut dyn BufRead,
    output: Box<dyn Write + Send>,
    drain: Duration,
) -> io::Result<()> {
    let output: Output = Arc::new(Mutex::new(output));
    let flight = Arc::new(Flight::default());
    while let Some(line) = next(input)? {
        if let Some(error) = flight.broke() {
            return Err(error);
        }
        let taken = taken(line);
        if let Incoming::Called { id, call } = taken {
            take_call(caller, &output, &flight, id, call)?;
        } else if let Some(reply) = answer(&taken) {
            write(&output, &reply)?;
        }
    }
    let open = *awaited(&flight.landed, locked(&flight.count), drain, |count| *count > 0);
    if let Some(error) = flight.broke() {
        return Err(error);
    }
    if open > 0 {
        let waited = spanned(drain);
        let said = format!("the input ended, and {waited} later {open} of its calls had no answer");
        return Err(io::Error::new(io::ErrorKind::TimedOut, said));
    }
    Ok(())
}

fn taken(line: Line) -> Incoming {
    match line {
        Line::Text(text) => incoming(&text),
        Line::Unfit(reason) => Incoming::Garbled(reason),
    }
}

fn take_call(
    caller: &Arc<Caller>,
    output: &Output,
    flight: &Arc<Flight>,
    id: Id,
    call: Result<Call, Fault>,
) -> io::Result<()> {
    if !flight.admitted() {
        let busy = Err(Fault::Failed(TOO_MANY_CALLS.to_owned()));
        return write(output, &tool_answer(&id, &busy));
    }
    let (caller, output, landing) = (Arc::clone(caller), Arc::clone(output), Landing(Arc::clone(flight)));
    spawned("sift-mcp-call", move || {
        let answered = call.and_then(|call| caller.call(&call));
        let written = write(&output, &tool_answer(&id, &answered));
        landing.settle(written);
    })
    .map(drop)
}

enum Line {
    Text(String),
    Unfit(String),
}

fn next(input: &mut dyn BufRead) -> io::Result<Option<Line>> {
    loop {
        let mut line = Vec::new();
        if input.take(MOST_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(None);
        }
        if !line.ends_with(b"\n") && u64::try_from(line.len()).is_ok_and(|length| length >= MOST_LINE) {
            skip(input)?;
            return Ok(Some(Line::Unfit(OVERLONG.to_owned())));
        }
        let text = match String::from_utf8(line) {
            Ok(text) => text,
            Err(error) => return Ok(Some(Line::Unfit(format!("the line is not UTF-8: {error}")))),
        };
        if !text.trim().is_empty() {
            return Ok(Some(Line::Text(text)));
        }
    }
}

fn skip(input: &mut dyn BufRead) -> io::Result<()> {
    loop {
        let mut rest = Vec::new();
        if input.take(MOST_LINE).read_until(b'\n', &mut rest)? == 0 || rest.ends_with(b"\n") {
            return Ok(());
        }
    }
}

struct Landing(Arc<Flight>);

impl Landing {
    fn settle(self, written: io::Result<()>) {
        if let Err(error) = written {
            locked(&self.0.broken).get_or_insert(error);
        }
    }
}

impl Drop for Landing {
    fn drop(&mut self) {
        land(&self.0);
    }
}

fn land(flight: &Flight) {
    let mut count = locked(&flight.count);
    *count = count.saturating_sub(1);
    drop(count);
    flight.landed.notify_all();
}

fn write(output: &Output, line: &str) -> io::Result<()> {
    let mut output = locked(output);
    output.write_all(line.as_bytes())?;
    output.write_all(b"\n")?;
    output.flush()
}
