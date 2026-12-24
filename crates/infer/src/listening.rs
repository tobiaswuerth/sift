use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sift_core::held::nap;
use sift_core::time::{Clock, Deadline};
use sift_proto::message::{Message, Model};
use sift_proto::stream::send;
use sift_sched::pool::spawned;
use sift_tls::duplex::{Hurry, TlsLink};
use sift_tls::identity::Presented;

use crate::journal::Journal;
pub use crate::journal::WorkerLog;
use crate::loaded::Loaded;
use crate::seats::{CallerSeat, CallerSeats};
pub use crate::seats::{MOST_ARRIVALS, MOST_CALLERS, MOST_UNGREETED};
use crate::serve::{ModelServing, greeted};
use crate::tether::{CutOff, Vigil, WayOut};

pub const CALLER_IDLE: Duration = Duration::from_mins(15);
pub const GREETING_WAIT: Duration = Duration::from_secs(5);
pub const REPLY_WAIT: Duration = Duration::from_secs(30);
const REFUSED_NAP: Duration = Duration::from_millis(100);
const DOOR_LOOK: Duration = Duration::from_mins(15);
const LOADING_STILL: &str = "the model worker is still loading its model: ask again in a while";
const FULL: &str = "the model worker answers as many callers as it can: ask again when one of them has left";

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

pub struct Runnable {
    pub model: Loaded,
    pub described: Model,
}

#[derive(Clone)]
pub struct ModelReception {
    pub ready: Arc<OnceLock<Runnable>>,
    pub token: String,
    pub presented: Presented,
    pub clock: Arc<dyn Clock>,
    pub patience: CallerPatience,
    pub journal: Journal,
}

impl ModelReception {
    fn attend(&self, stream: TcpStream, seat: &mut CallerSeat) -> io::Result<()> {
        stream.set_nodelay(true)?;
        let deadline = Deadline::within(self.clock.as_ref(), self.patience.greeting);
        let hurry = Hurry { clock: Arc::clone(&self.clock), deadline };
        let link = TlsLink::received(stream, &self.presented, hurry).map_err(io::Error::other)?;
        let answered = self.answer(&link, seat);
        link.cut();
        answered
    }

    fn answer(&self, link: &TlsLink, seat: &mut CallerSeat) -> io::Result<()> {
        let mut talking = link.clone();
        if !greeted(&self.token, &mut link.clone(), &mut talking)? {
            self.journal.note_caller("a caller was refused: it named another protocol version or a wrong token");
            return Ok(());
        }
        let Some(Runnable { model, described }) = self.ready.get() else {
            return send(&mut talking, &Message::Failed { id: 0, reason: LOADING_STILL.to_owned() });
        };
        if !seat.greet() {
            self.journal.note_caller(&format!("a caller was turned away: {MOST_CALLERS} are here already"));
            return send(&mut talking, &Message::Failed { id: 0, reason: FULL.to_owned() });
        }
        self.patience.settle(link)?;
        let serving = ModelServing { model, described, clock: &self.clock, journal: Some(&self.journal) };
        serving.answer(link.clone(), &mut talking)
    }

    fn admit(&self, stream: TcpStream, seats: &Arc<CallerSeats>) -> io::Result<()> {
        if seats.make_room() {
            let waiting = format!("{MOST_ARRIVALS} were waiting already");
            self.journal.note_caller(&format!("a caller that did not greet was hung up on to make room: {waiting}"));
        }
        let Some(mut seat) = seats.seat(stream.try_clone()?) else {
            self.journal.note_caller(&format!("a caller was turned away: {MOST_UNGREETED} have yet to greet"));
            return Ok(());
        };
        let reception = self.clone();
        let running = spawned("sift-model-caller", move || {
            if let Err(error) = reception.attend(stream, &mut seat) {
                reception.journal.note_caller(&format!("a caller was dropped: {error}"));
            }
            drop(seat);
        })?;
        drop(running);
        Ok(())
    }

    pub fn receive(&self, callers: &mut dyn Iterator<Item = io::Result<TcpStream>>) {
        let seats = Arc::new(CallerSeats::default());
        for caller in callers {
            if let Err(error) = caller.and_then(|stream| self.admit(stream, &seats)) {
                nap(REFUSED_NAP);
                self.journal.note_caller(&format!("a caller could not be taken: {error}"));
            }
        }
        seats.await_leaving();
    }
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
        let (address, vigil) = (listener.local_addr()?, Vigil::begin(&clock));
        let journal = Journal::new(log, Arc::clone(&clock));
        let (watch, mut noted) = (vigil.watch(), journal.writer());
        let watching = spawned("sift-model-vigil", move || watch.keep(CutOff { log: &mut noted, ending }))?;
        drop(watching);
        let (patience, ready) = (CallerPatience::default(), Arc::new(OnceLock::new()));
        let shared = Arc::clone(&ready);
        let reception = ModelReception { ready: shared, token, presented, clock, patience, journal: journal.clone() };
        let (telling, ended) = sync_channel::<()>(1);
        let receiving = spawned("sift-model-door", move || {
            reception.receive(&mut listener.incoming());
            drop(telling);
        })?;
        drop(receiving);
        let Runnable { model, described } = load()?;
        let device = described.device.clone();
        ready.get_or_init(|| Runnable { model: model.watched(vigil), described });
        journal.note(&format!("answering on {address} with {device}"))?;
        while matches!(ended.recv_timeout(DOOR_LOOK), Err(RecvTimeoutError::Timeout)) {}
        Ok(())
    }
}
