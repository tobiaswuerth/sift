use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::rc::Rc;

use zip::read::{ZipArchive, ZipFile, ZipReadOptions};

use crate::fault::ConvertFault;
use crate::input::Input;

const MOST_ENTRIES: usize = 1 << 12;
const MOST_UNPACKED: u64 = 512 << 20;

pub(crate) struct Archive<'a> {
    inner: ZipArchive<Input<'a>>,
    names: BTreeMap<String, ListedEntry>,
    spent: Rc<Cell<u64>>,
}

#[derive(Clone)]
pub(crate) struct ListedEntry {
    pub(crate) name: String,
    index: usize,
}

pub(crate) struct ArchiveEntry<'b, 'a> {
    file: ZipFile<'b, Input<'a>>,
    spent: Rc<Cell<u64>>,
}

impl<'a> Archive<'a> {
    pub(crate) fn open(input: Input<'a>) -> Result<Self, ConvertFault> {
        let unread = |error| ConvertFault::Refused(format!("the file is not a readable archive: {error}"));
        let archive = ZipArchive::new(input).map_err(unread)?;
        if archive.len() > MOST_ENTRIES {
            return Err(ConvertFault::Refused(format!(
                "the archive holds {} entries, more than the converter reads",
                archive.len()
            )));
        }
        let twice = || ConvertFault::Refused("the archive names one entry twice".to_owned());
        if archive.has_duplicate_names() {
            return Err(twice());
        }
        if let Some(name) = archive.file_names_raw().find(|name| !enclosed(name)) {
            let shown = String::from_utf8_lossy(name);
            return Err(ConvertFault::Refused(format!("the archive holds an entry outside its folder: `{shown}`")));
        }
        let mut names = BTreeMap::new();
        for (index, written) in archive.file_names().enumerate() {
            let name = written.map_err(unread)?.into_owned();
            if names.insert(name.to_ascii_lowercase(), ListedEntry { name, index }).is_some() {
                return Err(twice());
            }
        }
        Ok(Self { inner: archive, names, spent: Rc::new(Cell::new(0)) })
    }

    pub(crate) fn listed(&self) -> Vec<ListedEntry> {
        self.names.values().filter(|listed| !listed.name.ends_with(['/', '\\'])).cloned().collect()
    }

    pub(crate) fn entry(&mut self, name: &str) -> Result<Option<ArchiveEntry<'_, 'a>>, ConvertFault> {
        let Some(listed) = self.find(name) else { return Ok(None) };
        self.held(&listed).map(Some)
    }

    pub(crate) fn find(&self, name: &str) -> Option<ListedEntry> {
        self.names.get(&name.to_ascii_lowercase()).cloned()
    }

    pub(crate) fn held(&mut self, listed: &ListedEntry) -> Result<ArchiveEntry<'_, 'a>, ConvertFault> {
        let name = &listed.name;
        let options = ZipReadOptions::new().enforce_header_consistency(true);
        let file = self
            .inner
            .by_index_with_options(listed.index, options)
            .map_err(|error| ConvertFault::Refused(format!("the archive entry `{name}` cannot be read: {error}")))?;
        if file.size() > MOST_UNPACKED {
            return Err(ConvertFault::Refused(format!(
                "the archive entry `{name}` unpacks to a size larger than the converter reads"
            )));
        }
        Ok(ArchiveEntry { file, spent: Rc::clone(&self.spent) })
    }
}

impl ArchiveEntry<'_, '_> {
    pub(crate) fn size(&self) -> u64 {
        self.file.size()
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

fn overrun() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the archive entry unpacks beyond the size limit")
}

pub(crate) fn enclosed(name: &[u8]) -> bool {
    if name.is_empty() || name.first().is_some_and(|byte| matches!(byte, b'/' | b'\\')) {
        return false;
    }
    if name.contains(&b'\0') {
        return false;
    }
    name.split(|byte| matches!(byte, b'/' | b'\\')).all(|part| part != b".." && !part.contains(&b':'))
}
