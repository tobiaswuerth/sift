use std::io;
use std::path::Path;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};

use crate::failure::Failure;

pub const LONGEST_DENIAL: Duration = Duration::from_secs(2);
const FIRST_PAUSE: Duration = Duration::from_millis(1);

pub fn insisted<T>(
    clock: &dyn Clock,
    path: &Path,
    barred: fn(&io::Error) -> bool,
    mut act: impl FnMut() -> io::Result<T>,
) -> Result<io::Result<T>, Failure> {
    let deadline = Deadline::within(clock, LONGEST_DENIAL);
    let mut pause = FIRST_PAUSE;
    let mut tries = 1_u32;
    loop {
        let done = act();
        if !done.as_ref().is_err_and(barred) {
            return Ok(done);
        }
        if deadline.passed(clock) {
            return Err(Failure::Barred { path: path.to_owned(), tries });
        }
        clock.rest(pause.min(deadline.left(clock)));
        pause = pause.saturating_mul(2);
        tries = tries.saturating_add(1);
    }
}

#[cfg(windows)]
const HELD_BY_ANOTHER: i32 = 32;

#[cfg(windows)]
#[must_use]
pub fn held_elsewhere(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(HELD_BY_ANOTHER)
}

#[cfg(unix)]
#[must_use]
pub const fn held_elsewhere(_error: &io::Error) -> bool {
    false
}
