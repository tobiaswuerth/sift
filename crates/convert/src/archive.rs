use std::cell::Cell;
use std::io::{self, Cursor, Read};
use std::rc::Rc;

use zip::read::{ZipArchive, ZipFile, ZipReadOptions};
use zip::result::ZipError;

use crate::fault::ConvertFault;

const MOST_ENTRIES: usize = 1 << 12;
const MOST_UNPACKED: u64 = 32 << 20;
const MOST_PATH_BYTES: usize = 512;

pub(crate) struct Archive<'a> {
    inner: ZipArchive<Cursor<&'a [u8]>>,
    spent: Rc<Cell<u64>>,
}

pub(crate) struct ArchiveEntry<'b, 'a> {
    file: ZipFile<'b, Cursor<&'a [u8]>>,
    spent: Rc<Cell<u64>>,
}

impl<'a> Archive<'a> {
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self, ConvertFault> {
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| refused("readable", &error))?;
        if archive.len() > MOST_ENTRIES {
            return Err(ConvertFault::Refused(format!(
                "the archive holds {} entries, more than the converter reads",
                archive.len()
            )));
        }
        if archive.has_duplicate_names() {
            return Err(ConvertFault::Refused("the archive names one entry twice".to_owned()));
        }
        if let Some(name) = archive.file_names_raw().find(|name| !enclosed(name)) {
            let shown = String::from_utf8_lossy(name);
            return Err(ConvertFault::Refused(format!("the archive holds an entry outside its folder: `{shown}`")));
        }
        Ok(Self { inner: archive, spent: Rc::new(Cell::new(0)) })
    }

    pub(crate) fn entry(&mut self, name: &str) -> Result<Option<ArchiveEntry<'_, 'a>>, ConvertFault> {
        let options = ZipReadOptions::new().enforce_header_consistency(true);
        let file = match self.inner.by_name_with_options(name, options) {
            Ok(file) => file,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(error) => {
                return Err(ConvertFault::Refused(format!("the archive entry `{name}` cannot be read: {error}")));
            }
        };
        if file.size() > MOST_UNPACKED {
            return Err(ConvertFault::Refused(format!(
                "the archive entry `{name}` unpacks to a size larger than the converter reads"
            )));
        }
        Ok(Some(ArchiveEntry { file, spent: Rc::clone(&self.spent) }))
    }
}

impl Read for ArchiveEntry<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let spent = self.spent.get();
        let left = MOST_UNPACKED.checked_sub(spent).ok_or_else(overrun)?;
        if left == 0 {
            let mut probe = [0_u8; 1];
            return if self.file.read(&mut probe)? == 0 { Ok(0) } else { Err(overrun()) };
        }
        let room = u64::try_from(buf.len()).unwrap_or(u64::MAX).min(left);
        let limit = usize::try_from(room).unwrap_or(0);
        let part = buf.get_mut(..limit).ok_or_else(overrun)?;
        let read = self.file.read(part)?;
        let added = u64::try_from(read).map_err(io::Error::other)?;
        self.spent.set(spent.checked_add(added).ok_or_else(overrun)?);
        Ok(read)
    }
}

fn refused(what: &str, error: &impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Refused(format!("the office file is not a {what} archive: {error}"))
}

fn overrun() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the archive entry unpacks beyond the size limit")
}

fn enclosed(name: &[u8]) -> bool {
    if name.is_empty() || name.first().is_some_and(|byte| matches!(byte, b'/' | b'\\')) {
        return false;
    }
    if name.contains(&b'\0') {
        return false;
    }
    name.split(|byte| matches!(byte, b'/' | b'\\')).all(|part| part != b".." && !part.contains(&b':'))
}

pub(crate) fn resolve(base: &str, target: &str) -> Result<String, ConvertFault> {
    let outside = || ConvertFault::Refused(format!("the file references `{target}` outside its archive"));
    if target.is_empty() || target.starts_with('/') || target.contains(['\\', ':', '\0']) {
        return Err(outside());
    }
    let mut parts: Vec<&str> = base.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(outside());
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if joined.is_empty() || joined.len() > MOST_PATH_BYTES {
        return Err(outside());
    }
    Ok(joined)
}
