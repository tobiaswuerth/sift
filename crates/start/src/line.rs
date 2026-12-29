use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

const QUOTE: u16 = 0x22;
const BACKSLASH: u16 = 0x5c;
const SPACE: u16 = 0x20;
const END: u16 = 0;
const ZERO_INSIDE: &str = "nul byte found in provided data";

fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let units: Vec<u16> = text.encode_wide().collect();
    if units.contains(&END) { Err(io::Error::new(io::ErrorKind::InvalidInput, ZERO_INSIDE)) } else { Ok(units) }
}

fn ended(mut units: Vec<u16>) -> Vec<u16> {
    units.push(END);
    units
}

fn escaped(piece: &[u16]) -> Vec<u16> {
    let trailing = piece.iter().rev().take_while(|unit| **unit == BACKSLASH).count();
    piece.iter().copied().chain(std::iter::repeat_n(BACKSLASH, trailing)).collect()
}

fn quoted(argument: &[u16]) -> Vec<u16> {
    let pieces: Vec<_> = argument.split(|unit| *unit == QUOTE).map(escaped).collect();
    let body = pieces.join([BACKSLASH, QUOTE].as_slice());
    [[QUOTE].as_slice(), body.as_slice(), [QUOTE].as_slice()].concat()
}

pub(crate) struct Launch {
    pub(crate) path: Vec<u16>,
    pub(crate) line: Vec<u16>,
    pub(crate) folder: Vec<u16>,
}

impl Launch {
    pub(crate) fn new(program: &Path, folder: &Path, arguments: &[OsString]) -> io::Result<Self> {
        let path = wide(program.as_os_str())?;
        let mut line = quoted(&path);
        for argument in arguments {
            line.push(SPACE);
            line.extend(quoted(&wide(argument)?));
        }
        Ok(Self { path: ended(path), line: ended(line), folder: ended(wide(folder.as_os_str())?) })
    }
}
