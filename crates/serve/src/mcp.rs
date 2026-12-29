use std::io::{self, BufRead, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::{Asker, locked};
use sift_core::time::spanned;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_sched::pool::spawned;

use crate::client::{Caller, call_for, clocked, starting_engine};
use crate::flight::{AT_WORK, Admission, CallCard, ENGINE_STARTS, Flight, work};
use crate::wire::rpc::{Id, Incoming, ProgressToken, answer, incoming, tool_answer};

const MOST_LINE: u64 = 8 << 20;
pub const MCP_DRAIN: Duration = Duration::from_secs(60);
const PROGRESS_EVERY: Duration = Duration::from_secs(5);
const TOO_MANY_CALLS: &str = "too many calls at once: wait for an answer first";
const STILL_RUNNING: &str = "too many cancelled calls still run: wait a moment, then ask again";
const OVERLONG: &str = "the line is longer than 8 MiB";

type Output = Arc<Mutex<Box<dyn Write + Send>>>;

struct Calling {
    id: Id,
    call: Result<Call, Fault>,
    token: Option<ProgressToken>,
}

#[derive(Clone)]
struct McpSession {
    caller: Arc<Caller>,
    output: Output,
    flight: Arc<Flight>,
}

pub fn serve(
    caller: &Arc<Caller>,
    input: &mut dyn BufRead,
    output: Box<dyn Write + Send>,
    drain: Duration,
) -> io::Result<()> {
    let session =
        McpSession { caller: Arc::clone(caller), output: Arc::new(Mutex::new(output)), flight: Arc::default() };
    while let Some(line) = next(input)? {
        if let Some(error) = session.flight.broke() {
            return Err(error);
        }
        session.handle(taken(line))?;
    }
    let open = session.flight.closed(drain);
    if let Some(error) = session.flight.broke() {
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

impl McpSession {
    fn handle(&self, message: Incoming) -> io::Result<()> {
        if let Incoming::Called { id, call, token } = message {
            return self.take(Calling { id, call, token });
        }
        if let Incoming::Cancelled(id) = &message {
            self.flight.cancel(id);
        }
        answer(&message).map_or(Ok(()), |reply| write(&self.output, &reply))
    }

    fn take(&self, calling: Calling) -> io::Result<()> {
        let Calling { id, call, token } = calling;
        let work = call.as_ref().map_or(AT_WORK, work);
        let asker = Asker::default();
        let card = CallCard { id: id.clone(), token, work, asker: asker.clone() };
        let ticket = match self.flight.admitted(card) {
            Admission::Admitted(ticket) => ticket,
            Admission::Full => return self.refuse(&id, TOO_MANY_CALLS),
            Admission::Crowded => return self.refuse(&id, STILL_RUNNING),
        };
        let landing = Landing { flight: Arc::clone(&self.flight), ticket };
        let session = self.clone();
        spawned("sift-mcp-call", move || {
            let answered = call.and_then(|call| call_for(&session.caller, &call, &asker));
            if session.flight.answering(landing.ticket)
                && let Err(error) = write(&session.output, &tool_answer(&id, &answered))
            {
                session.flight.fail(error);
            }
            drop(landing);
        })
        .map(drop)?;
        if !self.flight.unticked() {
            return Ok(());
        }
        let beating = self.clone();
        spawned("sift-mcp-progress", move || beating.tick()).map(drop)
    }

    fn refuse(&self, id: &Id, reason: &str) -> io::Result<()> {
        write(&self.output, &tool_answer(id, &Err(Fault::Failed(reason.to_owned()))))
    }

    fn tick(&self) {
        let clock = clocked(&self.caller);
        loop {
            clock.rest(PROGRESS_EVERY);
            let mut output = locked(&self.output);
            let starting = starting_engine(&self.caller).then_some(ENGINE_STARTS);
            let Some(due) = self.flight.beats(starting) else { return };
            if let Err(error) = due.iter().try_for_each(|line| emit(&mut **output, line)) {
                self.flight.fail(error);
                return;
            }
        }
    }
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

struct Landing {
    flight: Arc<Flight>,
    ticket: u64,
}

impl Drop for Landing {
    fn drop(&mut self) {
        self.flight.land(self.ticket);
    }
}

fn write(output: &Output, line: &str) -> io::Result<()> {
    emit(&mut **locked(output), line)
}

fn emit(output: &mut dyn Write, line: &str) -> io::Result<()> {
    output.write_all(line.as_bytes())?;
    output.write_all(b"\n")?;
    output.flush()
}
