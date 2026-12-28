use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::time::Duration;

pub fn age(folder: &Path, by: Duration) -> io::Result<()> {
    for held in fs::read_dir(folder)? {
        let path = held?.path();
        if path.is_dir() {
            age(&path, by)?;
        } else {
            let earlier = fs::metadata(&path)?.modified()?.checked_sub(by);
            let earlier = earlier.ok_or_else(|| io::Error::other("no time is that long ago"))?;
            File::options().write(true).open(&path)?.set_modified(earlier)?;
        }
    }
    Ok(())
}
