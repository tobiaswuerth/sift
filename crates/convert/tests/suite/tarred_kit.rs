use std::fs::File;
use std::io::{Seek, SeekFrom, Write};

use sift_proto::converting::Sent;
use sift_proto::readout::Readout;

use crate::office::{Tested, read_sent};

pub(crate) const BLOCK: usize = 512;
pub(crate) const NO_ARCHIVE: &str = "the file is not a readable archive";
const END: usize = 2 * BLOCK;
const SIZE_AT: usize = 124;
const SUM_AT: usize = 148;
const STORED_BLOCK: usize = 65_535;
const GZIP_HEAD: [u8; 10] = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
const LONGEST_RUN: u64 = 258;

fn put(block: &mut [u8], at: usize, bytes: &[u8]) {
    if let Some(part) = block.get_mut(at..at.saturating_add(bytes.len())) {
        part.copy_from_slice(bytes);
    }
}

pub(crate) fn resealed(bytes: &mut [u8], at: usize) {
    let Some(block) = bytes.get_mut(at..at.saturating_add(BLOCK)) else { return };
    put(block, SUM_AT, b"        ");
    let sum: u64 = block.iter().map(|byte| u64::from(*byte)).sum();
    put(block, SUM_AT, format!("{sum:06o}\0 ").as_bytes());
}

pub(crate) fn octal(size: usize) -> [u8; 12] {
    let mut field = [0; 12];
    put(&mut field, 0, format!("{size:011o}").as_bytes());
    field
}

pub(crate) fn binary(size: u64) -> [u8; 12] {
    let mut field = [0; 12];
    put(&mut field, 0, &[0x80]);
    put(&mut field, 4, &size.to_be_bytes());
    field
}

pub(crate) fn resized(bytes: &mut [u8], at: usize, field: &[u8; 12]) {
    put(bytes, at.saturating_add(SIZE_AT), field);
    resealed(bytes, at);
}

pub(crate) fn header(name: &[u8], kind: u8, size: &[u8; 12], prefix: &[u8]) -> Vec<u8> {
    let mut block = vec![0; BLOCK];
    put(&mut block, 0, name.get(..100).unwrap_or(name));
    put(&mut block, 100, b"0000644\0");
    put(&mut block, SIZE_AT, size);
    put(&mut block, 156, &[kind]);
    put(&mut block, 257, b"ustar\x0000");
    put(&mut block, 345, prefix);
    resealed(&mut block, 0);
    block
}

pub(crate) fn member(kind: u8, name: &[u8], body: &[u8]) -> Vec<u8> {
    let mut bytes = header(name, kind, &octal(body.len()), b"");
    bytes.extend_from_slice(body);
    bytes.resize(bytes.len().next_multiple_of(BLOCK), 0);
    bytes
}

pub(crate) fn file(name: &str, body: &[u8]) -> Vec<u8> {
    member(b'0', name.as_bytes(), body)
}

pub(crate) fn long_name(name: &str) -> Vec<u8> {
    member(b'L', b"././@LongLink", format!("{name}\0").as_bytes())
}

pub(crate) fn record(key: &str, value: &str) -> String {
    let base = key.len().saturating_add(value.len()).saturating_add(3);
    let mut length = base;
    while length != base.saturating_add(length.to_string().len()) {
        length = base.saturating_add(length.to_string().len());
    }
    format!("{length} {key}={value}\n")
}

pub(crate) fn pax(records: &str) -> Vec<u8> {
    member(b'x', b"PaxHeaders/entry", records.as_bytes())
}

pub(crate) fn tar(members: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = members.concat();
    bytes.resize(bytes.len().saturating_add(END), 0);
    bytes
}

pub(crate) fn plain(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let members: Vec<Vec<u8>> = entries.iter().map(|(name, body)| file(name, body)).collect();
    tar(&members)
}

fn crc(bytes: &[u8]) -> u32 {
    let table: Vec<u32> = (0_u32..256)
        .map(|index| {
            (0..8).fold(index, |value, _| if value & 1 == 1 { (value >> 1) ^ 0xedb8_8320 } else { value >> 1 })
        })
        .collect();
    let folded = bytes.iter().fold(u32::MAX, |value, byte| {
        let [low, ..] = value.to_le_bytes();
        table.get(usize::from(low ^ byte)).copied().unwrap_or(0) ^ (value >> 8)
    });
    !folded
}

pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
    let mut bytes = GZIP_HEAD.to_vec();
    let mut parts: Vec<&[u8]> = data.chunks(STORED_BLOCK).collect();
    if parts.is_empty() {
        parts.push(b"");
    }
    let count = parts.len();
    for (index, part) in parts.into_iter().enumerate() {
        let length = u16::try_from(part.len()).unwrap_or(u16::MAX);
        bytes.push(u8::from(index.saturating_add(1) == count));
        bytes.extend_from_slice(&length.to_le_bytes());
        bytes.extend_from_slice(&(!length).to_le_bytes());
        bytes.extend_from_slice(part);
    }
    let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
    bytes.extend_from_slice(&crc(data).to_le_bytes());
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes
}

pub(crate) struct Runs {
    bytes: Vec<u8>,
    pending: u32,
    filled: u32,
}

impl Runs {
    pub(crate) fn new() -> Self {
        let mut runs = Self { bytes: GZIP_HEAD.to_vec(), pending: 0, filled: 0 };
        runs.bits(0b011, 3);
        runs
    }

    fn bits(&mut self, value: u32, count: u32) {
        self.pending |= value << self.filled;
        self.filled = self.filled.saturating_add(count);
        while self.filled >= 8 {
            let [low, ..] = self.pending.to_le_bytes();
            self.bytes.push(low);
            self.pending >>= 8;
            self.filled = self.filled.saturating_sub(8);
        }
    }

    fn code(&mut self, code: u32, length: u32) {
        self.bits(code.reverse_bits() >> u32::BITS.saturating_sub(length), length);
    }

    fn literal(&mut self, byte: u8) {
        match byte {
            0..=143 => self.code(0x30 + u32::from(byte), 8),
            _ => self.code(0x100 + u32::from(byte), 9),
        }
    }

    pub(crate) fn held(mut self, data: &[u8]) -> Self {
        for byte in data {
            self.literal(*byte);
        }
        self
    }

    pub(crate) fn zeros(mut self, count: u64) -> Self {
        let Some(mut left) = count.checked_sub(1) else { return self };
        self.literal(0);
        while left >= LONGEST_RUN {
            self.code(0xc5, 8);
            self.code(0, 5);
            left = left.saturating_sub(LONGEST_RUN);
        }
        for _ in 0..left {
            self.literal(0);
        }
        self
    }

    fn ended(mut self) -> Vec<u8> {
        self.code(0, 7);
        self.bits(0, 7);
        self.bytes
    }

    pub(crate) fn unverified(self) -> Vec<u8> {
        [self.ended(), vec![0; 8]].concat()
    }

    pub(crate) fn verified(self, data: &[u8]) -> Vec<u8> {
        let size = u32::try_from(data.len()).unwrap_or(0);
        [self.ended(), crc(data).to_le_bytes().to_vec(), size.to_le_bytes().to_vec()].concat()
    }
}

pub(crate) fn sparse(name: &str, entries: &[(&str, usize)]) -> Tested<Vec<Readout>> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join(name);
    let mut written = File::create(&path)?;
    for (entry, size) in entries {
        written.write_all(&header(entry.as_bytes(), b'0', &octal(*size), b""))?;
        written.seek(SeekFrom::Current(i64::try_from(size.next_multiple_of(BLOCK))?))?;
    }
    written.write_all(&[0; END])?;
    let size = written.metadata()?.len();
    drop(written);
    read_sent(name, Sent::Path { path: path.to_string_lossy().into_owned(), size })
}

pub(crate) fn read_as(name: &str, bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent(name, Sent::Bytes(bytes))
}

pub(crate) fn refusal_of(name: &str, bytes: Vec<u8>) -> Tested<String> {
    Ok(read_as(name, bytes).err().ok_or("a refusal")?.to_string())
}
