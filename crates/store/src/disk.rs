use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline};

use crate::failure::Failure;
use crate::files::{Draft, Files, OpenFiles, Space};
use crate::handles::{Handles, MOST_IDLE};
use crate::patience::{held_elsewhere, insisted};

const READ_STEP: usize = 8 << 20;
const SPOILED: &[i32] = if cfg!(windows) { &[23, 323, 1392] } else { &[74, 117] };
const SPOILED_OR_GONE: &[i32] = if cfg!(windows) { &[27, 30, 1117] } else { &[5] };
pub(crate) const BESIDE: &str = "probe";
const UNPERMITTED: &str = "give permission to read it, then try again";

struct OpenHandles {
    clock: Arc<dyn Clock>,
    handles: Handles<File>,
}

pub struct Disk {
    open: OpenHandles,
}

impl From<Arc<dyn Clock>> for Disk {
    fn from(clock: Arc<dyn Clock>) -> Self {
        Self { open: OpenHandles { clock, handles: Handles::new(MOST_IDLE) } }
    }
}

impl<T: Clock + 'static> From<Arc<T>> for Disk {
    fn from(clock: Arc<T>) -> Self {
        let clock: Arc<dyn Clock> = clock;
        Self::from(clock)
    }
}

impl Space for Disk {
    fn free(&self, folder: &Path) -> Result<u64, Failure> {
        checked_read(fs4::available_space(folder), folder)
    }

    fn kept(&self) -> Option<&dyn OpenFiles> {
        Some(&self.open)
    }
}

impl OpenFiles for OpenHandles {
    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        in_time(self.clock.as_ref(), path, deadline)?;
        whole(self.handles.lent(path, || File::open(path), |file| stretch(file, from, length)), path)
    }

    fn remove_now(&self, path: &Path) -> Result<(), Failure> {
        let removed = self.handles.closed(&[path], || delete(path));
        let barred = removed.as_ref().is_err_and(held_elsewhere);
        if barred { Err(Failure::Barred { path: path.to_owned(), tries: 1 }) } else { checked(removed, path) }
    }

    fn changed(&self, path: &Path) -> Result<u64, Failure> {
        last_changed(&whole(fs::metadata(path), path)?, path)
    }
}

fn delete(path: &Path) -> io::Result<()> {
    if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}

fn in_time(clock: &dyn Clock, path: &Path, deadline: Deadline) -> Result<(), Failure> {
    if deadline.passed(clock) { Err(Failure::Late(path.to_owned())) } else { Ok(()) }
}

impl Files for Disk {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        whole(fs::metadata(path), path).map(|found| found.len())
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        in_time(self.open.clock.as_ref(), path, deadline)?;
        whole(File::open(path).and_then(|mut file| stretch(&mut file, from, length)), path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let file = created(path, OpenOptions::new().write(true).create_new(true))?;
        Ok(Box::new(Written { file, path: path.to_owned() }))
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        with_parent(to)?;
        let rename = || self.open.handles.closed(&[from, to], || fs::rename(from, to));
        checked(insisted(self.open.clock.as_ref(), from, held_elsewhere, rename)?, from)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        with_parent(to)?;
        let linked = fs::hard_link(from, to);
        let sought = if matches!(&linked, Err(error) if error.kind() == io::ErrorKind::NotFound) { from } else { to };
        checked(linked, sought)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        let remove = || self.open.handles.closed(&[path], || delete(path));
        checked(insisted(self.open.clock.as_ref(), path, held_elsewhere, remove)?, path)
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
}

fn stretch(file: &mut File, from: u64, length: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    while wide(bytes.len()) < length {
        let held = bytes.len();
        let step = far(length.saturating_sub(wide(held))).min(READ_STEP);
        bytes.resize(held.saturating_add(step), 0);
        file.read_exact(bytes.get_mut(held..).unwrap_or_default())?;
    }
    Ok(bytes)
}

fn spoiled(error: &io::Error, path: &Path) -> bool {
    let among = |codes: &[i32]| error.raw_os_error().is_some_and(|code| codes.contains(&code));
    error.kind() == io::ErrorKind::UnexpectedEof
        || among(SPOILED)
        || (among(SPOILED_OR_GONE) && write_beside(path).is_ok())
}

fn write_beside(path: &Path) -> io::Result<()> {
    let probe = path.with_added_extension(BESIDE);
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(&probe)?;
    let kept = file.write_all(BESIDE.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    fs::remove_file(&probe).and(kept)
}

pub fn whole<T>(read: io::Result<T>, path: &Path) -> Result<T, Failure> {
    match read {
        Err(error) if spoiled(&error, path) => Err(Failure::Damaged(path.to_owned())),
        read => checked_read(read, path),
    }
}

pub fn last_changed(found: &Metadata, path: &Path) -> Result<u64, Failure> {
    let time = checked_read(found.modified(), path)?;
    Ok(time.duration_since(UNIX_EPOCH).map_or(0, |since| u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)))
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
    } else if kind == io::ErrorKind::PermissionDenied {
        Failure::Refused { path: path.to_owned(), reason: format!("{error}: {UNPERMITTED}") }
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
fn settle(folder: &Path) -> io::Result<()> {
    flush(folder)
}

#[cfg(not(unix))]
fn flush(folder: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    let opened = std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, DIRECTORY_HANDLE);
    opened.open(folder)?.sync_all()
}
