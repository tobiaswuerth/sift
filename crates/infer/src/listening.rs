use std::io::{self, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked, nap};
use sift_core::time::{Clock, Deadline};
use sift_proto::message::Model;
use sift_sched::pool::spawned;
use sift_tls::duplex::{Hurry, TlsLink};
use sift_tls::identity::Presented;

use crate::loaded::Loaded;
use crate::serve::{answer_all, welcome};
use crate::tether::{CutOff, Vigil, WayOut};

pub const MOST_CALLERS: usize = 64;
pub const CALLER_IDLE: Duration = Duration::from_mins(15);
pub const GREETING_WAIT: Duration = Duration::from_secs(5);
pub const REPLY_WAIT: Duration = Duration::from_secs(30);
const LEAVING_WAIT: Duration = Duration::from_secs(5);
const REFUSED_NAP: Duration = Duration::from_millis(100);

pub type WorkerLog = Arc<Mutex<Box<dyn Write + Send>>>;

struct Logged {
    log: WorkerLog,
}

impl Write for Logged {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.log).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        locked(&self.log).flush()
    }
}

#[derive(Clone, Copy)]
pub struct CallerPatience {
    pub greeting: Duration,
    pub idle: Duration,
    pub reply: Duration,
}

impl CallerPatience {
    pub fn settle(&self, link: &TlsLink) -> io::Result<()> {
        link.settle(Some(self.idle), Some(self.reply))
    }
}

impl Default for CallerPatience {
    fn default() -> Self {
        Self { greeting: GREETING_WAIT, idle: CALLER_IDLE, reply: REPLY_WAIT }
    }
}

#[derive(Clone)]
pub struct ModelReception {
    pub model: Loaded,
    pub described: Model,
    pub token: String,
    pub presented: Presented,
    pub clock: Arc<dyn Clock>,
    pub patience: CallerPatience,
}

#[derive(Default)]
struct CallerSeats {
    taken: Mutex<usize>,
    freed: Condvar,
}

struct CallerSeat {
    seats: Arc<CallerSeats>,
}

impl CallerSeats {
    fn seat(self: &Arc<Self>) -> Option<CallerSeat> {
        let mut taken = locked(&self.taken);
        if *taken >= MOST_CALLERS {
            return None;
        }
        *taken = taken.saturating_add(1);
        drop(taken);
        Some(CallerSeat { seats: Arc::clone(self) })
    }

    fn await_leaving(&self) {
        let left = awaited(&self.freed, locked(&self.taken), LEAVING_WAIT, |taken| *taken > 0);
        drop(left);
    }
}

impl Drop for CallerSeat {
    fn drop(&mut self) {
        let mut taken = locked(&self.seats.taken);
        *taken = taken.saturating_sub(1);
        drop(taken);
        self.seats.freed.notify_all();
    }
}

fn note(log: &WorkerLog, said: &str) -> io::Result<()> {
    writeln!(locked(log), "sift-model: {said}")
}

impl ModelReception {
    fn attend(&self, stream: TcpStream) -> io::Result<()> {
        stream.set_nodelay(true)?;
        let deadline = Deadline::within(self.clock.as_ref(), self.patience.greeting);
        let hurry = Hurry { clock: Arc::clone(&self.clock), deadline };
        let link = TlsLink::received(stream, &self.presented, hurry).map_err(io::Error::other)?;
        let answered = self.answer(&link);
        link.cut();
        answered
    }

    fn answer(&self, link: &TlsLink) -> io::Result<()> {
        let mut talking = link.clone();
        let welcomed = welcome(&self.described, &self.token, &mut link.clone(), &mut talking)?;
        if !welcomed {
            return Ok(());
        }
        self.patience.settle(link)?;
        answer_all(&self.model, &self.described, link.clone(), &mut talking)
    }

    fn admit(&self, stream: TcpStream, seats: &Arc<CallerSeats>, log: &WorkerLog) -> io::Result<()> {
        let Some(seat) = seats.seat() else {
            return note(log, &format!("a caller was turned away: {MOST_CALLERS} are here already"));
        };
        let (reception, told) = (self.clone(), Arc::clone(log));
        let running = spawned("sift-model-caller", move || {
            let dropped =
                reception.attend(stream).map_err(|error| note(&told, &format!("a caller was dropped: {error}")));
            drop(dropped);
            drop(seat);
        })?;
        drop(running);
        Ok(())
    }

    pub fn receive(&self, callers: &mut dyn Iterator<Item = io::Result<TcpStream>>, log: &WorkerLog) {
        let seats = Arc::new(CallerSeats::default());
        for caller in callers {
            let admitted = caller.and_then(|stream| self.admit(stream, &seats, log)).map_err(|error| {
                nap(REFUSED_NAP);
                note(log, &format!("a caller could not be taken: {error}"))
            });
            drop(admitted);
        }
        seats.await_leaving();
    }
}

pub struct Runnable {
    pub model: Loaded,
    pub described: Model,
}

pub struct ModelDoor {
    pub listener: TcpListener,
    pub token: String,
    pub presented: Presented,
    pub clock: Arc<dyn Clock>,
    pub log: WorkerLog,
    pub ending: WayOut,
}

impl ModelDoor {
    pub fn serve<Fault: From<io::Error>>(self, load: impl FnOnce() -> Result<Runnable, Fault>) -> Result<(), Fault> {
        let Self { listener, token, presented, clock, log, ending } = self;
        let vigil = Vigil::begin(&clock);
        let (watch, mut noted) = (vigil.watch(), Logged { log: Arc::clone(&log) });
        let watching = spawned("sift-model-vigil", move || watch.keep(CutOff { log: &mut noted, ending }))?;
        drop(watching);
        let Runnable { model, described } = load()?;
        note(&log, &format!("answering on {} with {}", listener.local_addr()?, described.device))?;
        let patience = CallerPatience::default();
        let reception = ModelReception { model: model.watched(vigil), described, token, presented, clock, patience };
        reception.receive(&mut listener.incoming(), &log);
        Ok(())
    }
}
