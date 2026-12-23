use std::fmt;

use crate::num::{far, wide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damaged;

impl fmt::Display for Damaged {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the bytes end early or hold a value out of range")
    }
}

impl std::error::Error for Damaged {}

impl From<std::num::TryFromIntError> for Damaged {
    fn from(_: std::num::TryFromIntError) -> Self {
        Self
    }
}

impl From<std::str::Utf8Error> for Damaged {
    fn from(_: std::str::Utf8Error) -> Self {
        Self
    }
}

const FLAG_CLEAR: u8 = 0;
const FLAG_SET: u8 = 1;

#[derive(Debug, Default)]
pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub fn byte(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn number(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.bytes.push(low(value) | 0x80);
            value >>= 7;
        }
        self.bytes.push(low(value));
    }

    pub fn long(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.number(wide(bytes.len()));
        self.raw(bytes);
    }

    pub fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    #[must_use]
    pub fn written(&self) -> u64 {
        wide(self.bytes.len())
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

const fn low(value: u64) -> u8 {
    let [low, ..] = value.to_le_bytes();
    low
}

pub fn flag(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        FLAG_CLEAR => Ok(false),
        FLAG_SET => Ok(true),
        _ => Err(Damaged),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    #[must_use]
    pub const fn rest(&self) -> &'a [u8] {
        self.rest
    }

    pub fn byte(&mut self) -> Result<u8, Damaged> {
        let (first, rest) = self.rest.split_first().ok_or(Damaged)?;
        self.rest = rest;
        Ok(*first)
    }

    pub fn number(&mut self) -> Result<u64, Damaged> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            if shift == 63 && byte & 0x7e != 0 {
                return Err(Damaged);
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Damaged)
    }

    pub fn small(&mut self) -> Result<u32, Damaged> {
        Ok(u32::try_from(self.number()?)?)
    }

    pub fn long(&mut self) -> Result<u64, Damaged> {
        let (first, rest) = self.rest.split_first_chunk::<8>().ok_or(Damaged)?;
        self.rest = rest;
        Ok(u64::from_le_bytes(*first))
    }

    pub fn raw(&mut self, length: usize) -> Result<&'a [u8], Damaged> {
        let (taken, rest) = self.rest.split_at_checked(length).ok_or(Damaged)?;
        self.rest = rest;
        Ok(taken)
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], Damaged> {
        let length = self.number()?;
        self.raw(far(length))
    }

    pub fn text(&mut self) -> Result<&'a str, Damaged> {
        Ok(std::str::from_utf8(self.bytes()?)?)
    }
}
