use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt::Display;
use std::fs::{self, File, Metadata};
use std::io::{self, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;

use sift_core::num::wide;

use crate::fault::{ConvertFault, FILE_CHANGED};

const MOST_WHOLE: u64 = 64 << 20;
const TOO_LARGE: &str = "is larger than 64 MiB: split the file";

pub(crate) enum Input<'a> {
    Held(Cursor<&'a [u8]>),
    Opened(BufReader<WatchedFile>),
}

pub(crate) struct WatchedFile {
    file: File,
    broke: Rc<RefCell<Option<String>>>,
}

impl<'a> Input<'a> {
    pub(crate) const fn held(bytes: &'a [u8]) -> Self {
        Self::Held(Cursor::new(bytes))
    }

    pub(crate) fn named<T>(
        path: &Path,
        size: u64,
        read: impl FnOnce(Input<'static>) -> Result<T, ConvertFault>,
    ) -> Result<T, ConvertFault> {
        let file = readable(File::open(path))?;
        let before = readable(file.metadata())?;
        if before.len() != size {
            return Err(ConvertFault::Changed(FILE_CHANGED.to_owned()));
        }
        let broke = Rc::new(RefCell::new(None));
        let found = read(Input::Opened(BufReader::new(WatchedFile { file, broke: Rc::clone(&broke) })));
        if let Some(error) = broke.take() {
            return Err(unread(&error));
        }
        let after = readable(fs::metadata(path))?;
        if same(&before, &after) { found } else { Err(ConvertFault::Changed(FILE_CHANGED.to_owned())) }
    }

    pub(crate) fn begins_with(&mut self, signature: &[u8]) -> Result<bool, ConvertFault> {
        let mut first = Vec::new();
        let read = self.by_ref().take(wide(signature.len())).read_to_end(&mut first);
        readable(read.and_then(|_| self.rewind()))?;
        Ok(first == signature)
    }

    pub(crate) fn whole(self) -> Result<Cow<'a, [u8]>, ConvertFault> {
        let file = match self {
            Self::Held(held) => return Ok(Cow::Borrowed(held.into_inner())),
            Self::Opened(file) => file,
        };
        let mut bytes = Vec::new();
        let read = readable(file.take(MOST_WHOLE.saturating_add(1)).read_to_end(&mut bytes))?;
        if u64::try_from(read).unwrap_or(u64::MAX) > MOST_WHOLE {
            return Err(ConvertFault::Refused(TOO_LARGE.to_owned()));
        }
        Ok(Cow::Owned(bytes))
    }
}

impl Read for WatchedFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf).inspect_err(|error| *self.broke.borrow_mut() = Some(error.to_string()))
    }
}

impl Seek for WatchedFile {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

impl Read for Input<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Held(held) => held.read(buf),
            Self::Opened(file) => file.read(buf),
        }
    }
}

impl Seek for Input<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match self {
            Self::Held(held) => held.seek(pos),
            Self::Opened(file) => file.seek(pos),
        }
    }
}

fn readable<T>(read: io::Result<T>) -> Result<T, ConvertFault> {
    read.map_err(|error| unread(&error))
}

fn unread(error: &dyn Display) -> ConvertFault {
    ConvertFault::Changed(format!("cannot be read: {error}"))
}

fn same(before: &Metadata, after: &Metadata) -> bool {
    let stamped = |first| after.modified().is_ok_and(|second| first == second);
    before.len() == after.len() && before.modified().is_ok_and(stamped)
}
