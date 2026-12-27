use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

#[cfg(windows)]
const IN_USE: i32 = 32;
#[cfg(windows)]
const NOBODY: u32 = 0;
#[cfg(windows)]
const ONLY_READERS: u32 = 1;

#[cfg(windows)]
fn in_use(error: &io::Error) -> bool {
    error.raw_os_error() == Some(IN_USE)
}

#[cfg(windows)]
#[must_use]
pub fn kind_of(error: &io::Error) -> io::ErrorKind {
    if in_use(error) { io::ErrorKind::ResourceBusy } else { error.kind() }
}

#[cfg(windows)]
pub fn whole(path: &Path) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    match OpenOptions::new().create(true).truncate(false).read(true).write(true).share_mode(NOBODY).open(path) {
        Err(error) if in_use(&error) => Ok(None),
        opened => opened.map(Some),
    }
}

#[cfg(windows)]
pub fn shared(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new().read(true).share_mode(ONLY_READERS).open(path)
}

#[cfg(unix)]
#[must_use]
pub fn kind_of(error: &io::Error) -> io::ErrorKind {
    error.kind()
}

#[cfg(unix)]
pub fn whole(path: &Path) -> io::Result<Option<File>> {
    let file = match OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(None),
        opened => opened?,
    };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        locked => locked.map(|()| Some(file)).map_err(io::Error::from),
    }
}

#[cfg(unix)]
pub fn shared(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).open(path)?;
    file.try_lock_shared()?;
    Ok(file)
}
