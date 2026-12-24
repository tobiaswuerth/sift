use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::fault::Fault;
use sift_sched::pool::alongside;

use crate::setup::console::{Console, unwritten};

pub const WATCHED_EVERY: Duration = Duration::from_millis(200);
const CLEARED: &str = "\r\u{1b}[K";

fn passed(so_far: Duration, usual: Option<Duration>) -> String {
    let seconds = so_far.as_secs();
    match usual.map(|usual| usual.as_secs()) {
        None => format!("{seconds} s"),
        Some(usual) if seconds > usual => format!("{seconds} s, longer than usual"),
        Some(usual) => format!("{seconds} s of about {usual} s"),
    }
}

pub(crate) fn watched<T>(
    console: &mut Console<'_>,
    clock: &dyn Clock,
    usual: Option<Duration>,
    act: impl FnOnce() -> T,
) -> Result<T, Fault> {
    if !console.attended || !console.screen.drawn() {
        return Ok(act());
    }
    let began = clock.now();
    let (acting, ended) = sync_channel::<()>(0);
    let (said, every) = (&mut *console.said, console.watched_every);
    let look = move || {
        while ended.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
            write!(said, "{CLEARED}  {}", passed(clock.now().since(began), usual))?;
            said.flush()?;
        }
        write!(said, "{CLEARED}")
    };
    let watched = alongside("sift-setup-look", vec![look], |_refused| {
        let _acting = acting;
        act()
    });
    watched.jobs.into_iter().try_for_each(|shown| shown.map_err(unwritten)?.map_err(unwritten))?;
    Ok(watched.main)
}
