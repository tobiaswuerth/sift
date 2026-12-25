use std::io::{self, Read};
use std::ops::Range;

use sift_core::num::far;

use crate::codepage;
use crate::fault::ConvertFault;

const TAR_BLOCK: usize = 512;
const TAR_NAME: Range<usize> = 0..100;
const TAR_SIZE: Range<usize> = 124..136;
const TAR_SUM: Range<usize> = 148..156;
const TAR_KIND: usize = 156;
const TAR_PREFIX: Range<usize> = 345..500;
const MOST_TAR_NAME: u64 = 64 << 10;
const PASSED_AT_ONCE: u64 = 16 << 20;
const HEADS_AT_ONCE: u32 = 1 << 15;
const OCTAL: u64 = 8;
const DECIMAL: u64 = 10;
const BYTE: u64 = 256;
const TAR_BINARY: u8 = 0x80;
const NO_TAR: &str = "the file is not a readable archive";
const CUT: &str = "it ends inside an entry";

pub(crate) struct Tar<R> {
    source: R,
    noted: Noted,
    owed: u64,
    silent: u64,
    heads: u32,
    ended: bool,
}

#[derive(Default)]
struct Noted {
    name: Option<String>,
    size: Option<u64>,
}

pub(crate) struct TarEntry {
    pub(crate) name: String,
    pub(crate) size: u64,
}

pub(crate) enum TarStep {
    Entry(TarEntry),
    Passing,
    End,
}

enum TarKind {
    File,
    LongName,
    Extended,
    Aside,
    Other,
}

fn torn(reason: impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Refused(format!("{NO_TAR}: {reason}"))
}

fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    codepage::unstated(bytes.get(..end).unwrap_or(bytes))
}

fn number(field: &[u8], base: u64) -> Option<u64> {
    let mut digits = field.iter().filter(|byte| !matches!(byte, b' ' | 0));
    digits.try_fold(0_u64, |value, byte| {
        let digit = u64::from((*byte).checked_sub(b'0').filter(|digit| u64::from(*digit) < base)?);
        value.checked_mul(base)?.checked_add(digit)
    })
}

fn sized(field: &[u8]) -> Option<u64> {
    match field.split_first() {
        Some((first, rest)) if first & TAR_BINARY != 0 => {
            let start = u64::from(first & !TAR_BINARY);
            rest.iter().try_fold(start, |value, byte| value.checked_mul(BYTE)?.checked_add(u64::from(*byte)))
        }
        _ => number(field, OCTAL),
    }
}

fn sound(head: &[u8]) -> bool {
    let counted =
        |range: Range<usize>| head.get(range).map(|part| part.iter().map(|byte| u64::from(*byte)).sum::<u64>());
    let blank = u64::from(b' ').saturating_mul(u64::try_from(TAR_SUM.len()).unwrap_or(u64::MAX));
    let (Some(whole), Some(stated)) = (counted(0..head.len()), counted(TAR_SUM)) else { return false };
    let summed = whole.saturating_sub(stated).saturating_add(blank);
    head.get(TAR_SUM).and_then(|field| number(field, OCTAL)) == Some(summed)
}

fn named(head: &[u8]) -> String {
    let part = |range: Range<usize>| head.get(range).map_or_else(String::new, text);
    let (prefix, name) = (part(TAR_PREFIX), part(TAR_NAME));
    if prefix.is_empty() { name } else { format!("{prefix}/{name}") }
}

fn kind(head: &[u8]) -> TarKind {
    match head.get(TAR_KIND) {
        Some(b'0' | 0 | b'7') => TarKind::File,
        Some(b'L') => TarKind::LongName,
        Some(b'x') => TarKind::Extended,
        Some(b'K' | b'g') => TarKind::Aside,
        _ => TarKind::Other,
    }
}

fn noted(records: &[u8]) -> Option<Noted> {
    let (mut rest, mut noted) = (records, Noted::default());
    while let Some(space) = rest.iter().position(|byte| *byte == b' ') {
        let length = far(number(rest.get(..space)?, DECIMAL)?);
        let record = rest.get(space.checked_add(1)?..length)?;
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        if let Some(path) = record.strip_prefix(b"path=") {
            noted.name = Some(text(path));
        }
        if let Some(size) = record.strip_prefix(b"size=") {
            noted.size = Some(number(size, DECIMAL)?);
        }
        rest = rest.get(length..)?;
    }
    Some(noted)
}

fn tidy(name: &str) -> &str {
    name.trim_start_matches("./")
}

impl<R: Read> Tar<R> {
    pub(crate) fn new(source: R) -> Self {
        Self { source, noted: Noted::default(), owed: 0, silent: 0, heads: 0, ended: false }
    }

    pub(crate) fn step(&mut self) -> Result<TarStep, ConvertFault> {
        loop {
            let part = self.owed.min(PASSED_AT_ONCE.saturating_sub(self.silent));
            self.skip(part)?;
            self.owed = self.owed.saturating_sub(part);
            if self.owed > 0 {
                self.silent = 0;
                return Ok(TarStep::Passing);
            }
            self.silent = self.silent.saturating_add(part);
            if self.ended {
                return self.drained();
            }
            if self.heads >= HEADS_AT_ONCE {
                self.heads = 0;
                return Ok(TarStep::Passing);
            }
            let Some(head) = self.head()? else {
                self.ended = true;
                continue;
            };
            self.heads = self.heads.saturating_add(1);
            let size = head.get(TAR_SIZE).and_then(sized).ok_or_else(|| torn("an entry states no size"))?;
            match kind(&head) {
                TarKind::File => return Ok(TarStep::Entry(self.filed(&head, size))),
                TarKind::LongName => self.noted.name = Some(text(&self.note(size)?)),
                TarKind::Extended => {
                    let records = self.note(size)?;
                    let found = noted(&records).ok_or_else(|| torn("an extended header cannot be read"))?;
                    self.noted = Noted { name: found.name.or_else(|| self.noted.name.take()), size: found.size };
                }
                TarKind::Aside => self.owed = padded(size)?,
                TarKind::Other => (self.noted, self.owed) = (Noted::default(), padded(size)?),
            }
        }
    }

    fn drained(&mut self) -> Result<TarStep, ConvertFault> {
        let more = self.passed(PASSED_AT_ONCE)? == PASSED_AT_ONCE;
        Ok(if more { TarStep::Passing } else { TarStep::End })
    }

    fn filed(&mut self, head: &[u8], stated: u64) -> TarEntry {
        let Noted { name: renamed, size } = std::mem::take(&mut self.noted);
        let written = renamed.unwrap_or_else(|| named(head));
        TarEntry { name: tidy(&written).to_owned(), size: size.unwrap_or(stated) }
    }

    fn head(&mut self) -> Result<Option<Vec<u8>>, ConvertFault> {
        let mut head = Vec::with_capacity(TAR_BLOCK);
        let read = self.source.by_ref().take(u64::try_from(TAR_BLOCK).unwrap_or(u64::MAX)).read_to_end(&mut head);
        read.map_err(torn)?;
        if head.is_empty() || head.iter().all(|byte| *byte == 0) {
            return Ok(None);
        }
        if head.len() == TAR_BLOCK && sound(&head) { Ok(Some(head)) } else { Err(torn("a header does not add up")) }
    }

    fn note(&mut self, size: u64) -> Result<Vec<u8>, ConvertFault> {
        self.held(size, MOST_TAR_NAME)?.ok_or_else(|| torn("an entry's name is longer than is read"))
    }

    pub(crate) fn held(&mut self, size: u64, most: u64) -> Result<Option<Vec<u8>>, ConvertFault> {
        if size > most {
            self.owed = padded(size)?;
            return Ok(None);
        }
        let mut bytes = Vec::with_capacity(far(size));
        let read = self.source.by_ref().take(size).read_to_end(&mut bytes).map_err(torn)?;
        if u64::try_from(read).unwrap_or(u64::MAX) < size {
            return Err(torn(CUT));
        }
        self.skip(padded(size)?.saturating_sub(size))?;
        Ok(Some(bytes))
    }

    fn skip(&mut self, count: u64) -> Result<(), ConvertFault> {
        if self.passed(count)? < count { Err(torn(CUT)) } else { Ok(()) }
    }

    fn passed(&mut self, most: u64) -> Result<u64, ConvertFault> {
        io::copy(&mut self.source.by_ref().take(most), &mut io::sink()).map_err(torn)
    }
}

fn padded(size: u64) -> Result<u64, ConvertFault> {
    let block = u64::try_from(TAR_BLOCK).unwrap_or(u64::MAX);
    size.checked_next_multiple_of(block).ok_or_else(|| torn("an entry states a size beyond reading"))
}
