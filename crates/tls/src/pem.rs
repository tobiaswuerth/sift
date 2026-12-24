use std::path::Path;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::mistrust::Mistrust;

const MOST_PEM: u64 = 1 << 20;
const PEM_PATIENCE: Duration = Duration::from_secs(5);

fn unread(failure: &Failure) -> Mistrust {
    Mistrust::Unread(failure.to_string())
}

pub fn pem(files: &dyn Files, clock: &dyn Clock, file: &Path) -> Result<Vec<u8>, Mistrust> {
    let length = files.length(file).map_err(|failure| unread(&failure))?;
    if length > MOST_PEM {
        return Err(Mistrust::Unread(format!("{} holds more than {} MiB", file.display(), MOST_PEM >> 20)));
    }
    files.read(file, 0, length, Deadline::within(clock, PEM_PATIENCE)).map_err(|failure| unread(&failure))
}
