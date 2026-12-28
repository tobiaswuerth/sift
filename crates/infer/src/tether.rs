use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, RecvError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment, spanned};
pub use sift_proto::ending::STUCK_EXIT;
use sift_sched::pool::spawned;

const LOOK: Duration = Duration::from_millis(50);
pub const PACKING: Duration = Duration::from_mins(35);
pub const PARTING: Duration = Duration::from_secs(1);
const MOST_A_LOOK: Duration = Duration::from_mins(1);
const PIECES_AHEAD: usize = 4;
const PIECE_BYTES: usize = 64 << 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attendance {
    Packing,
    Attended,
    Parted,
    Finished,
}

impl Attendance {
    const fn most(self) -> Option<Duration> {
        match self {
            Self::Packing => Some(PACKING),
            Self::Parted => Some(PARTING),
            Self::Attended | Self::Finished => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Attending {
    attendance: Attendance,
    seen: Moment,
    spent: Duration,
}

impl Attending {
    const fn begin(attendance: Attendance, now: Moment) -> Self {
        Self { attendance, seen: now, spent: Duration::ZERO }
    }

    fn look(&mut self, now: Moment) {
        self.spent = self.spent.saturating_add(now.since(self.seen).min(MOST_A_LOOK));
        self.seen = now;
    }

    fn over(&self) -> bool {
        self.attendance == Attendance::Finished || self.attendance.most().is_some_and(|most| self.spent >= most)
    }
}

struct Tether {
    reached: Mutex<Attending>,
    clock: Arc<dyn Clock>,
}

impl Tether {
    fn begin(clock: &Arc<dyn Clock>, attendance: Attendance) -> Arc<Self> {
        let reached = Mutex::new(Attending::begin(attendance, clock.now()));
        Arc::new(Self { reached, clock: Arc::clone(clock) })
    }

    fn reach(&self, attendance: Attendance) {
        let mut reached = locked(&self.reached);
        if reached.attendance != Attendance::Finished {
            *reached = Attending::begin(attendance, self.clock.now());
        }
    }

    fn end(&self) -> Attendance {
        loop {
            let mut reached = locked(&self.reached);
            reached.look(self.clock.now());
            if reached.over() {
                return reached.attendance;
            }
            drop(reached);
            self.clock.rest(LOOK);
        }
    }
}

type InputPieces = Receiver<io::Result<Vec<u8>>>;

pub struct Tethered {
    pieces: InputPieces,
    held: io::Cursor<Vec<u8>>,
    tether: Arc<Tether>,
}

impl Tethered {
    fn piece(&self) -> io::Result<Vec<u8>> {
        match self.pieces.recv() {
            Ok(piece) => piece,
            Err(RecvError) => Ok(Vec::new()),
        }
    }
}

impl Read for Tethered {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tether.reach(Attendance::Attended);
        let read = self.held.read(buf)?;
        if read > 0 {
            return Ok(read);
        }
        self.held = io::Cursor::new(self.piece()?);
        self.held.read(buf)
    }
}

fn hand_on(mut input: impl Read, pieces: &SyncSender<io::Result<Vec<u8>>>) {
    let mut piece = vec![0; PIECE_BYTES];
    loop {
        let read = match input.read(&mut piece) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read.map(|count| piece.get(..count).unwrap_or_default().to_vec()),
        };
        let over = read.as_ref().map_or(true, Vec::is_empty);
        if pieces.send(read).is_err() || over {
            return;
        }
    }
}

impl Drop for Tethered {
    fn drop(&mut self) {
        self.tether.reach(Attendance::Parted);
    }
}

pub struct Passing {
    tether: Arc<Tether>,
    next: Attendance,
}

impl Drop for Passing {
    fn drop(&mut self) {
        self.tether.reach(self.next);
    }
}

#[derive(Clone, Copy)]
pub struct WayOut {
    pub leave: fn(u8) -> io::Result<()>,
    pub last: fn() -> !,
}

pub struct CutOff<'a> {
    pub log: &'a mut dyn Write,
    pub ending: WayOut,
}

impl CutOff<'_> {
    fn say(&mut self, said: &str) {
        let told = writeln!(self.log, "sift-model: {said}").and_then(|()| self.log.flush());
        drop(told);
    }

    fn cut(mut self, code: u8, said: &str, most: Duration) -> ! {
        self.say(&format!("{said} within {}: the program ends without it", spanned(most)));
        self.leave(code)
    }

    fn leave(mut self, code: u8) -> ! {
        if let Err(error) = (self.ending.leave)(code) {
            self.say(&format!("it could not end itself and breaks off: {error}"));
        }
        (self.ending.last)()
    }
}

pub struct Vigil {
    finishing: Passing,
}

impl Vigil {
    #[must_use]
    pub fn packing(clock: &Arc<dyn Clock>) -> Self {
        Self { finishing: Passing { tether: Tether::begin(clock, Attendance::Packing), next: Attendance::Finished } }
    }

    #[must_use]
    pub fn watch(&self) -> Watch {
        Watch { tether: Arc::clone(&self.finishing.tether) }
    }
}

pub struct Watch {
    tether: Arc<Tether>,
}

impl Watch {
    pub fn keep(self, cutting: CutOff<'_>) {
        if self.tether.end() == Attendance::Packing {
            cutting.cut(STUCK_EXIT, "the model was not packed", PACKING);
        }
    }
}

pub fn tethered<Outcome: Send + 'static>(
    input: impl Read + Send + 'static,
    clock: &Arc<dyn Clock>,
    cutting: CutOff<'_>,
    work: impl FnOnce(Tethered) -> io::Result<Outcome> + Send + 'static,
) -> io::Result<Outcome> {
    let tether = Tether::begin(clock, Attendance::Attended);
    let (handing, pieces) = sync_channel(PIECES_AHEAD);
    let reading = spawned("sift-model-input", move || hand_on(input, &handing))?;
    drop(reading);
    let held = Tethered { pieces, held: io::Cursor::default(), tether: Arc::clone(&tether) };
    let finishing = Passing { tether: Arc::clone(&tether), next: Attendance::Finished };
    let (telling, told) = sync_channel(1);
    let running = spawned("sift-model-work", move || {
        let sent = telling.send(work(held));
        drop(sent);
        drop(finishing);
    })?;
    drop(running);
    match tether.end() {
        Attendance::Parted => {
            cutting.cut(STUCK_EXIT, "the caller is gone and the model did not come to an end", PARTING)
        }
        Attendance::Packing | Attendance::Attended | Attendance::Finished => {
            told.try_recv().map_err(|error| io::Error::other(format!("the model's thread broke off: {error}")))?
        }
    }
}
