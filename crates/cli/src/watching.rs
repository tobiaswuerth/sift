use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

use anstyle_query::windows::enable_ansi_colors;
use anstyle_query::{no_color, term_supports_color};
use sift_core::time::Clock;
use sift_fetch::screen::Screen;
use sift_sched::pool::alongside;

pub const WATCHED_EVERY: Duration = Duration::from_millis(200);
const CLEARED: &str = "\r\u{1b}[K";

pub(crate) fn screen(shown: &impl IsTerminal) -> Screen {
    let drawing = term_supports_color() && enable_ansi_colors().unwrap_or(true);
    let drawn = if no_color() { Screen::Drawn } else { Screen::Coloured };
    if shown.is_terminal() && drawing { drawn } else { Screen::Lines }
}

fn passed(so_far: Duration, usual: Option<Duration>) -> String {
    let seconds = so_far.as_secs();
    match usual.map(|usual| usual.as_secs()) {
        None => format!("{seconds} s"),
        Some(usual) if seconds > usual => format!("{seconds} s, longer than usual"),
        Some(usual) => format!("{seconds} s of about {usual} s"),
    }
}

pub struct Look<'a> {
    pub said: &'a mut (dyn Write + Send),
    pub every: Option<Duration>,
}

pub(crate) fn watched<T>(
    look: Look<'_>,
    clock: &dyn Clock,
    usual: Option<Duration>,
    act: impl FnOnce() -> T,
) -> io::Result<T> {
    let Look { said, every: Some(every) } = look else { return Ok(act()) };
    let began = clock.now();
    let (acting, ended) = sync_channel::<()>(0);
    let looking = move || {
        while ended.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
            write!(said, "{CLEARED}  {}", passed(clock.now().since(began), usual))?;
            said.flush()?;
        }
        write!(said, "{CLEARED}")
    };
    let watched = alongside("sift-setup-look", vec![looking], |_refused| {
        let _acting = acting;
        act()
    });
    watched.jobs.into_iter().try_for_each(|shown| shown.map_err(io::Error::other)?)?;
    Ok(watched.main)
}
