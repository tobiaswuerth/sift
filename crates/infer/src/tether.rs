use std::io::{self, Read, Write};
use std::sync::mpsc::{Receiver, RecvError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment, spanned};
pub use sift_proto::ending::{LOADING, STUCK_EXIT, UNLOADED_EXIT};
use sift_sched::pool::spawned;

const LOOK: Duration = Duration::from_millis(50);
pub const PACKING: Duration = Duration::from_mins(35);
pub const FORSAKEN_LOAD: Duration = Duration::from_secs(10);
pub const PARTING: Duration = Duration::from_secs(1);
pub const RUNNING: Duration = Duration::from_mins(10);
const MOST_A_LOOK: Duration = Duration::from_mins(1);
const UNLOADED: &str = "the model was not loaded";
const PIECES_AHEAD: usize = 4;
const PIECE_BYTES: usize = 64 << 10;
const WHOLE_EXIT: u8 = 0;
const FAULTY_EXIT: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attendance {
    Packing,
    Loading,
    Forsaken,
    Attended,
    Running,
    Parted,
    Closing,
    Finished,
}

impl Attendance {
    const fn most(self) -> Option<Duration> {
        match self {
            Self::Packing => Some(PACKING),
            Self::Loading => Some(LOADING),
            Self::Forsaken => Some(FORSAKEN_LOAD),
            Self::Running => Some(RUNNING),
            Self::Parted | Self::Closing => Some(PARTING),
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
    fault: Mutex<Option<String>>,
    clock: Arc<dyn Clock>,
}

impl Tether {
    fn begin(clock: &Arc<dyn Clock>, attendance: Attendance) -> Arc<Self> {
        let reached = Mutex::new(Attending::begin(attendance, clock.now()));
        Arc::new(Self { reached, fault: Mutex::default(), clock: Arc::clone(clock) })
    }

    fn reach(&self, attendance: Attendance) {
        let last = attendance == Attendance::Finished;
        self.pass(attendance, |now| now != Attendance::Finished && (last || now != Attendance::Closing));
    }

    fn forsake(&self) {
        self.pass(Attendance::Forsaken, |now| now == Attendance::Loading);
    }

    fn pass(&self, next: Attendance, from: impl FnOnce(Attendance) -> bool) {
        let mut reached = locked(&self.reached);
        if from(reached.attendance) {
            *reached = Attending::begin(next, self.clock.now());
        }
    }

    fn close(&self, served: &io::Result<()>) {
        *locked(&self.fault) = served.as_ref().err().map(ToString::to_string);
        self.reach(Attendance::Closing);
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

    fn close(mut self, fault: Option<String>) -> ! {
        let Some(said) = fault else { self.leave(WHOLE_EXIT) };
        self.say(&said);
        self.leave(FAULTY_EXIT)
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
    const fn over(tether: Arc<Tether>) -> Self {
        Self { finishing: Passing { tether, next: Attendance::Finished } }
    }

    #[must_use]
    pub fn begin(clock: &Arc<dyn Clock>) -> Self {
        Self::over(Tether::begin(clock, Attendance::Loading))
    }

    #[must_use]
    pub fn packing(clock: &Arc<dyn Clock>) -> Self {
        Self::over(Tether::begin(clock, Attendance::Packing))
    }

    pub(crate) fn attend(&self) {
        self.finishing.tether.reach(Attendance::Attended);
    }

    #[must_use]
    pub fn running(&self) -> Passing {
        self.finishing.tether.reach(Attendance::Running);
        Passing { tether: Arc::clone(&self.finishing.tether), next: Attendance::Attended }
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
        match self.tether.end() {
            Attendance::Packing => cutting.cut(STUCK_EXIT, "the model was not packed", PACKING),
            Attendance::Loading => cutting.cut(UNLOADED_EXIT, UNLOADED, LOADING),
            Attendance::Running => cutting.cut(STUCK_EXIT, "a run of the model did not come to an end", RUNNING),
            Attendance::Forsaken
            | Attendance::Attended
            | Attendance::Parted
            | Attendance::Closing
            | Attendance::Finished => {}
        }
    }
}

pub fn tethered<Outcome: Send + 'static>(
    input: impl Read + Send + 'static,
    clock: &Arc<dyn Clock>,
    cutting: CutOff<'_>,
    work: impl FnOnce(Tethered) -> Outcome + Send + 'static,
) -> io::Result<Outcome> {
    let tether = Tether::begin(clock, Attendance::Loading);
    let (handing, pieces) = sync_channel(PIECES_AHEAD);
    let forsaking = Arc::clone(&tether);
    let reading = spawned("sift-model-input", move || {
        hand_on(input, &handing);
        forsaking.forsake();
    })?;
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
        Attendance::Loading => cutting.cut(UNLOADED_EXIT, UNLOADED, LOADING),
        Attendance::Forsaken => {
            cutting.cut(STUCK_EXIT, "the caller is gone and the model was not loaded", FORSAKEN_LOAD)
        }
        Attendance::Parted => {
            cutting.cut(STUCK_EXIT, "the caller is gone and the model did not come to an end", PARTING)
        }
        Attendance::Closing => {
            let fault = locked(&tether.fault).take();
            cutting.close(fault)
        }
        Attendance::Packing | Attendance::Attended | Attendance::Running | Attendance::Finished => {
            told.try_recv().map_err(|error| io::Error::other(format!("the model's thread broke off: {error}")))
        }
    }
}

pub fn attended<Held, Fault: From<io::Error> + Send + 'static>(
    input: impl Read + Send + 'static,
    clock: &Arc<dyn Clock>,
    cutting: CutOff<'_>,
    load: impl FnOnce() -> Result<Held, Fault> + Send + 'static,
    serve: impl FnOnce(&mut Held, Tethered) -> io::Result<()> + Send + 'static,
) -> io::Result<Result<(), Fault>> {
    tethered(input, clock, cutting, move |calls| {
        let tether = Arc::clone(&calls.tether);
        let mut held = load()?;
        let served = serve(&mut held, calls);
        tether.close(&served);
        drop(held);
        Ok(served?)
    })
}
