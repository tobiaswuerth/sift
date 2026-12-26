use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::holds::whole;
use crate::turns::{Clock, GLANCE};

const BUILT: &str = "target";
const RECORDING_LOCK: &str = "recording.lock";
pub const RECORDING_ELSEWHERE: &str = "another command records in this checkout: run this one again when it has ended";
pub const RECORDING_PATIENCE: Duration = Duration::from_mins(10);

fn taken(root: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(root.join(BUILT))?;
    whole(&root.join(BUILT).join(RECORDING_LOCK))
}

pub fn alone(root: &Path, say: &mut dyn FnMut(&str), act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> bool {
    held(taken(root), say, act)
}

pub fn patient(root: &Path, clock: &dyn Clock, say: &mut dyn FnMut(&str), act: impl FnOnce() -> bool) -> bool {
    let since = clock.now();
    let mut lock = taken(root);
    while matches!(lock, Ok(None)) && clock.now().saturating_sub(since) < RECORDING_PATIENCE {
        clock.rest(GLANCE);
        lock = taken(root);
    }
    held(lock, say, |_| act())
}

fn held(
    lock: io::Result<Option<File>>,
    say: &mut dyn FnMut(&str),
    act: impl FnOnce(&mut dyn FnMut(&str)) -> bool,
) -> bool {
    match lock {
        Ok(Some(lock)) => {
            let green = act(say);
            drop(lock);
            green
        }
        Ok(None) => {
            say(RECORDING_ELSEWHERE);
            false
        }
        Err(error) => {
            say(&format!("the checkout cannot be held for recording: {error}"));
            false
        }
    }
}
