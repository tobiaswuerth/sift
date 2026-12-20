use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sift_core::num::wide;
use sift_core::time::{Clock, Deadline, Moment};

use crate::failure::Failure;
use crate::files::{Draft, Files, Space};

pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self { origin: Instant::now() }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Moment {
        Moment::at(u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }

    fn rest(&self, span: Duration) {
        std::thread::sleep(span);
    }
}

pub struct Disk {
    clock: Arc<dyn Clock>,
}

impl From<Arc<dyn Clock>> for Disk {
    fn from(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl<T: Clock + 'static> From<Arc<T>> for Disk {
    fn from(clock: Arc<T>) -> Self {
        let clock: Arc<dyn Clock> = clock;
        Self { clock }
    }
}

impl Space for Disk {
    fn free(&self, folder: &Path) -> Result<u64, Failure> {
        checked_read(fs4::available_space(folder), folder)
    }
}

impl Files for Disk {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        checked_read(fs::metadata(path), path).map(|found| found.len())
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        if deadline.passed(self.clock.as_ref()) {
            return Err(Failure::Late(path.to_owned()));
        }
        let mut file = checked_read(File::open(path), path)?;
        checked_read(file.seek(SeekFrom::Start(from)), path)?;
        let mut bytes = Vec::new();
        checked_read(file.take(length).read_to_end(&mut bytes), path)?;
        if wide(bytes.len()) == length { Ok(bytes) } else { Err(Failure::Damaged(path.to_owned())) }
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let file = created(path, OpenOptions::new().write(true).create_new(true))?;
        Ok(Box::new(Written { file, path: path.to_owned() }))
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        with_parent(to)?;
        checked(fs::rename(from, to), from)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        with_parent(to)?;
        checked(fs::hard_link(from, to), to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        let removed = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        checked(removed, path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        let entries = match fs::read_dir(folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => checked_read(entries, folder)?,
        };
        let names = entries.map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()));
        let mut names = checked_read(names.collect::<io::Result<Vec<String>>>(), folder)?;
        names.sort_unstable();
        Ok(names)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        checked(settle(folder), folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        match fs::remove_dir_all(folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            erased => checked(erased, folder),
        }
    }
}

struct Written {
    file: File,
    path: std::path::PathBuf,
}

impl Draft for Written {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        checked(self.file.write_all(bytes), &self.path)
    }

    fn seal(self: Box<Self>) -> Result<(), Failure> {
        checked(self.file.sync_all(), &self.path)
    }
}

pub fn checked<T>(result: io::Result<T>, path: &Path) -> Result<T, Failure> {
    result.map_err(|error| {
        if error.kind() == io::ErrorKind::PermissionDenied {
            Failure::Denied(path.to_owned())
        } else {
            refused(&error, path)
        }
    })
}

pub fn checked_read<T>(result: io::Result<T>, path: &Path) -> Result<T, Failure> {
    result.map_err(|error| refused(&error, path))
}

fn refused(error: &io::Error, path: &Path) -> Failure {
    let kind = error.kind();
    if kind == io::ErrorKind::NotFound {
        Failure::Missing(path.to_owned())
    } else if kind == io::ErrorKind::AlreadyExists {
        Failure::Exists(path.to_owned())
    } else {
        Failure::Refused { path: path.to_owned(), reason: error.to_string() }
    }
}

pub(crate) fn created(path: &Path, options: &mut OpenOptions) -> Result<File, Failure> {
    with_parent(path)?;
    checked(private(options).open(path), path)
}

#[cfg(unix)]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600)
}

#[cfg(not(unix))]
const fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

fn with_parent(path: &Path) -> Result<(), Failure> {
    let parent = path.parent().unwrap_or(path);
    checked(folders(parent), parent)
}

#[cfg(unix)]
fn folders(folder: &Path) -> io::Result<()> {
    std::os::unix::fs::DirBuilderExt::mode(fs::DirBuilder::new().recursive(true), 0o700).create(folder)
}

#[cfg(not(unix))]
fn folders(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)
}

#[cfg(unix)]
fn settle(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

#[cfg(not(unix))]
const DIRECTORY_HANDLE: u32 = 0x0200_0000;

#[cfg(not(unix))]
static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(not(unix))]
fn settle(folder: &Path) -> io::Result<()> {
    match flush(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(error),
        Err(error) => {
            if !TOLD.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let _unwritten = writeln!(
                    std::io::stderr(),
                    "sift: the file system did not settle {}: {error}; the publish goes on",
                    folder.display()
                );
            }
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

#[cfg(not(unix))]
fn flush(folder: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    let opened = std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, DIRECTORY_HANDLE);
    opened.open(folder)?.sync_all()
}
