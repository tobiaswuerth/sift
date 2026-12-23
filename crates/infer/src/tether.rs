use std::io::{self, Read, Write};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment, spanned};
use sift_sched::pool::spawned;

const LOOK: Duration = Duration::from_millis(50);
pub const LOADING: Duration = Duration::from_mins(10);
pub const PARTING: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attendance {
    Loading,
    Attended,
    Parted,
    Finished,
}

impl Attendance {
    const fn most(self) -> Option<Duration> {
        match self {
            Self::Loading => Some(LOADING),
            Self::Parted => Some(PARTING),
            Self::Attended | Self::Finished => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Attending {
    attendance: Attendance,
    since: Moment,
}

struct Tether {
    reached: Mutex<Attending>,
    changed: Condvar,
    clock: Arc<dyn Clock>,
}

impl Tether {
    fn begin(clock: &Arc<dyn Clock>) -> Arc<Self> {
        let reached = Mutex::new(Attending { attendance: Attendance::Loading, since: clock.now() });
        Arc::new(Self { reached, changed: Condvar::new(), clock: Arc::clone(clock) })
    }

    fn reach(&self, attendance: Attendance) {
        *locked(&self.reached) = Attending { attendance, since: self.clock.now() };
        self.changed.notify_all();
    }

    fn end(&self) -> Attendance {
        let mut reached = locked(&self.reached);
        loop {
            let Attending { attendance, since } = *reached;
            let spent = self.clock.now().since(since);
            let overdue = attendance.most().is_some_and(|most| spent >= most);
            if overdue || attendance == Attendance::Finished {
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

struct Finishing {
    tether: Arc<Tether>,
}

impl Drop for Finishing {
    fn drop(&mut self) {
        self.tether.reach(Attendance::Finished);
    }
}

pub struct CutOff<'a> {
    pub log: &'a mut dyn Write,
    pub end: fn() -> !,
}

impl CutOff<'_> {
    fn cut(self, said: &str, most: Duration) -> ! {
        let told = writeln!(self.log, "sift-model: {said} within {}: the program ends without it", spanned(most));
        drop(told);
        (self.end)()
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
    let tether = Tether::begin(clock);
    let held = Tethered { input, tether: Arc::clone(&tether) };
    let finishing = Finishing { tether: Arc::clone(&tether) };
    let (telling, told) = sync_channel(1);
    let running = spawned("sift-model-work", move || {
        let sent = telling.send(work(held));
        drop(sent);
        drop(finishing);
    })?;
    drop(running);
    match tether.end() {
        Attendance::Loading => cutting.cut("the model was not loaded", LOADING),
        Attendance::Parted => cutting.cut("the caller is gone and the model did not come to an end", PARTING),
        Attendance::Attended | Attendance::Finished => {
            told.try_recv().map_err(|error| io::Error::other(format!("the model's thread broke off: {error}")))
        }
    }
}
