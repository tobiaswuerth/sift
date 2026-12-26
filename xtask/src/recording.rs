use std::fs::{self, File};
use std::io;
use std::path::Path;

use crate::holds::whole;

const BUILT: &str = "target";
const RECORDING_LOCK: &str = "recording.lock";
pub const RECORDING_ELSEWHERE: &str = "another command records in this checkout: run this one again when it has ended";

fn taken(root: &Path) -> io::Result<Option<File>> {
    fs::create_dir_all(root.join(BUILT))?;
    whole(&root.join(BUILT).join(RECORDING_LOCK))
}

pub fn alone(root: &Path, say: &mut dyn FnMut(&str), act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> bool {
    match taken(root) {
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
