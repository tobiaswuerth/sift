use std::io::{self, Read, Write};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment, spanned};
use sift_sched::pool::spawned;

const LOOK: Duration = Duration::from_millis(50);
pub const LOADING: Duration = Duration::from_mins(10);
pub const PARTING: Duration = Duration::from_secs(1);
pub const RUNNING: Duration = Duration::from_mins(10);
const MOST_A_LOOK: Duration = Duration::from_mins(1);
pub const STUCK_EXIT: u8 = 70;
const UNLOADED: &str = "the model was not loaded";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attendance {
    Loading,
    Attended,
    Running,
    Parted,
    Finished,
}

impl Attendance {
    const fn most(self) -> Option<Duration> {
        match self {
            Self::Loading => Some(LOADING),
            Self::Running => Some(RUNNING),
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
    changed: Condvar,
    clock: Arc<dyn Clock>,
}

impl Tether {
    fn begin(clock: &Arc<dyn Clock>, attendance: Attendance) -> Arc<Self> {
        let reached = Mutex::new(Attending::begin(attendance, clock.now()));
        Arc::new(Self { reached, changed: Condvar::new(), clock: Arc::clone(clock) })
    }

    fn reach(&self, attendance: Attendance) {
        *locked(&self.reached) = Attending::begin(attendance, self.clock.now());
        self.changed.notify_all();
    }

    fn end(&self) -> Attendance {
        let mut reached = locked(&self.reached);
        loop {
            reached.look(self.clock.now());
            let attendance = reached.attendance;
            if reached.over() {
                return attendance;
            }
            reached = awaited(&self.changed, reached, LOOK, |now| now.attendance == attendance);
        }
    }
}

pub struct Tethered<Input> {
    input: Input,
    tether: Arc<Tether>,
}

impl<Input: Read> Read for Tethered<Input> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tether.reach(Attendance::Attended);
        self.input.read(buf)
    }
}

impl<Input> Drop for Tethered<Input> {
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
    pub leave: fn() -> io::Result<()>,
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

    fn cut(mut self, said: &str, most: Duration) -> ! {
        self.say(&format!("{said} within {}: the program ends without it", spanned(most)));
        if let Err(error) = (self.ending.leave)() {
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
    pub fn begin(clock: &Arc<dyn Clock>) -> Self {
        let tether = Tether::begin(clock, Attendance::Loading);
        Self { finishing: Passing { tether, next: Attendance::Finished } }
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
            Attendance::Loading => cutting.cut(UNLOADED, LOADING),
            Attendance::Running => cutting.cut("a run of the model did not come to an end", RUNNING),
            Attendance::Attended | Attendance::Parted | Attendance::Finished => {}
        }
    }
}

pub fn tethered<Input, Outcome>(
    input: Input,
    clock: &Arc<dyn Clock>,
    cutting: CutOff<'_>,
    work: impl FnOnce(Tethered<Input>) -> Outcome + Send + 'static,
) -> io::Result<Outcome>
where
    Input: Send + 'static,
    Outcome: Send + 'static,
{
    let tether = Tether::begin(clock, Attendance::Loading);
    let held = Tethered { input, tether: Arc::clone(&tether) };
    let finishing = Passing { tether: Arc::clone(&tether), next: Attendance::Finished };
    let (telling, told) = sync_channel(1);
    let running = spawned("sift-model-work", move || {
        let sent = telling.send(work(held));
        drop(sent);
        drop(finishing);
    })?;
    drop(running);
    match tether.end() {
        Attendance::Loading => cutting.cut(UNLOADED, LOADING),
        Attendance::Parted => cutting.cut("the caller is gone and the model did not come to an end", PARTING),
        Attendance::Attended | Attendance::Running | Attendance::Finished => {
            told.try_recv().map_err(|error| io::Error::other(format!("the model's thread broke off: {error}")))
        }
    }
}
