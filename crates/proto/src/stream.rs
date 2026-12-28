use std::io::{self, Read, Write};

use sift_core::hash::checksum;
use sift_core::num::wide;

pub use crate::block::MOST_MESSAGE;
use crate::wired::Wired;

const BYTES_IN_MIB: u64 = 1 << 20;

const DAMAGED: &str = "a message arrived damaged";
const CUT_OFF: &str = "a message was cut off";

pub fn send<M: Wired>(to: &mut dyn Write, message: &M) -> io::Result<()> {
    frame(to, message)?;
    to.flush()
}

pub fn frame<M: Wired>(to: &mut dyn Write, message: &M) -> io::Result<()> {
    let body = message.encode();
    if wide(body.len()) > MOST_MESSAGE {
        let said = format!("a message larger than {} cannot be sent: send it in parts", sized(MOST_MESSAGE));
        return Err(io::Error::new(io::ErrorKind::InvalidInput, said));
    }
    to.write_all(&wide(body.len()).to_le_bytes())?;
    to.write_all(&checksum(&body).to_le_bytes())?;
    to.write_all(&body)
}

pub fn receive<M: Wired>(from: &mut dyn Read) -> io::Result<Option<M>> {
    receive_within(from, MOST_MESSAGE)
}

pub fn receive_within<M: Wired>(from: &mut dyn Read, most: u64) -> io::Result<Option<M>> {
    let mut length = [0_u8; 8];
    if !filled(from, &mut length)? {
        return Ok(None);
    }
    let mut sum = [0_u8; 8];
    if !filled(from, &mut sum)? {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, CUT_OFF));
    }
    let length = u64::from_le_bytes(length);
    if length > most {
        let said = format!("a message larger than {} was announced", sized(most));
        return Err(io::Error::new(io::ErrorKind::InvalidData, said));
    }
    let mut body = Vec::new();
    (&mut *from).take(length).read_to_end(&mut body)?;
    if wide(body.len()) != length {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, CUT_OFF));
    }
    if checksum(&body) != u64::from_le_bytes(sum) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, DAMAGED));
    }
    M::decode(&body)
        .map(Some)
        .map_err(|cause| io::Error::new(io::ErrorKind::InvalidData, format!("{DAMAGED}: {cause}")))
}

fn sized(bytes: u64) -> String {
    if bytes >= BYTES_IN_MIB {
        format!("{} MiB", bytes.div_euclid(BYTES_IN_MIB))
    } else {
        format!("{} KiB", bytes >> 10)
    }
}

fn filled(from: &mut dyn Read, head: &mut [u8]) -> io::Result<bool> {
    let whole = head.len();
    let mut rest = head;
    while !rest.is_empty() {
        let read = match from.read(rest) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read?,
        };
        if read == 0 {
            return if rest.len() == whole {
                Ok(false)
            } else {
                Err(io::Error::new(io::ErrorKind::UnexpectedEof, CUT_OFF))
            };
        }
        let Some((_, after)) = rest.split_at_mut_checked(read) else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a reader reported more bytes than it was given"));
        };
        rest = after;
    }
    Ok(true)
}
