use std::fs::{self, File};
use std::io::{self, Cursor, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_convert::serve;
use sift_proto::message::{Message, Sent};
use sift_proto::stream::{receive, send};

use crate::office::Tested;
use crate::pdf_kit::asked;
use crate::tarred_kit::{BLOCK, plain};
use crate::zipped::archive;

const CHANGED: &str = "changed while it was read: sync again";

struct Meddler<'a> {
    told: Vec<u8>,
    meddle: Option<Box<dyn FnOnce() -> io::Result<()> + 'a>>,
}

impl Write for Meddler<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.meddle.take().map_or(Ok(()), |meddle| meddle())?;
        self.told.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn answer(name: &str, path: &Path, meddle: impl FnOnce() -> io::Result<()>) -> Tested<Message> {
    let size = fs::metadata(path)?.len();
    let mut wire = Vec::new();
    send(&mut wire, &asked(1, name, Sent::Path { path: path.to_string_lossy().into_owned(), size }))?;
    let mut to = Meddler { told: Vec::new(), meddle: Some(Box::new(meddle)) };
    serve(&mut Cursor::new(wire), &mut to)?;
    let (mut answers, mut last) = (Cursor::new(to.told), None);
    while let Some(message) = receive(&mut answers)? {
        last = Some(message);
    }
    Ok(last.ok_or("an answer")?)
}

fn pack(folder: &Path) -> Tested<PathBuf> {
    let path = folder.join("pack.zip");
    fs::write(&path, archive(&[("one.txt", b"One\n"), ("two.txt", b"Two\n")])?)?;
    Ok(path)
}

#[test]
fn a_file_that_stays_as_it_was_is_read_and_one_that_changes_while_it_is_read_fails() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = pack(folder.path())?;
    let read = Message::Readouts { id: 1, readouts: Vec::new() };
    let changed = Message::Failed { id: 1, reason: CHANGED.to_owned() };
    assert_eq!(answer("pack.zip", &path, || Ok(()))?, read);
    let earlier = fs::metadata(&path)?.modified()?.checked_sub(Duration::from_mins(1)).ok_or("an earlier time")?;
    let touched = || File::options().write(true).open(&path)?.set_modified(earlier);
    assert_eq!(answer("pack.zip", &path, touched)?, changed);
    let grown = || {
        let mut file = File::options().append(true).open(&path)?;
        let before = file.metadata()?.modified()?;
        file.write_all(b"more")?;
        file.set_modified(before)
    };
    assert_eq!(answer("pack.zip", &path, grown)?, changed);
    Ok(())
}

#[test]
fn a_file_that_is_refused_and_changed_while_it_was_read_fails_and_is_not_refused() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("pack.tar");
    let whole = plain(&[("one.txt", b"One\n"), ("two.txt", b"Two\n")]);
    fs::write(&path, whole.get(..BLOCK * 3).ok_or("the first file and the head of the second")?)?;
    let refused = answer("pack.tar", &path, || Ok(()))?;
    assert!(matches!(refused, Message::Refused { id: 1, .. }), "{refused:?}");
    let earlier = fs::metadata(&path)?.modified()?.checked_sub(Duration::from_mins(1)).ok_or("an earlier time")?;
    let touched = || File::options().write(true).open(&path)?.set_modified(earlier);
    assert_eq!(answer("pack.tar", &path, touched)?, Message::Failed { id: 1, reason: CHANGED.to_owned() });
    Ok(())
}

#[test]
fn a_file_that_is_gone_once_it_was_read_fails_and_is_not_refused() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = pack(folder.path())?;
    let moved = folder.path().join("moved.zip");
    let Message::Failed { id: 1, reason } = answer("pack.zip", &path, || fs::rename(&path, &moved))? else {
        return Err("a failure".into());
    };
    assert!(reason.starts_with("cannot be read: "), "{reason}");
    Ok(())
}

#[test]
fn a_path_whose_bytes_cannot_be_read_fails_whatever_would_read_them() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    for name in ["pack.zip", "pack.tar", "pack.tar.gz", "plan.docx", "sales.xlsx", "note.eml", "notes.log", "quay.pdf"]
    {
        let path = folder.path().join(name);
        fs::create_dir(&path)?;
        let Message::Failed { id: 1, reason } = answer(name, &path, || Ok(()))? else {
            return Err(format!("{name} fails").into());
        };
        assert!(reason.starts_with("cannot be read: "), "{name}: {reason}");
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_file_that_another_program_locks_while_it_is_read_fails_and_is_not_refused() -> Tested<()> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("pack.zip");
    let filler: Vec<u8> = (0..1_u32 << 16).flat_map(|number| number.wrapping_mul(0x9E37_79B9).to_le_bytes()).collect();
    fs::write(&path, archive(&[("one.txt", b"One\n"), ("filler.log", &filler), ("two.txt", b"Two\n")])?)?;
    let lock = File::open(&path)?;
    let Message::Failed { id: 1, reason } = answer("pack.zip", &path, || lock.lock())? else {
        return Err("a failure".into());
    };
    assert!(reason.starts_with("cannot be read: "), "{reason}");
    Ok(())
}
