use std::io::{self, Read, Write};

use sift_core::hash::checksum;
use sift_core::num::{far, wide};

use crate::message::Message;

pub const MOST_MESSAGE: u64 = 256 << 20;

pub fn send(to: &mut dyn Write, message: &Message) -> io::Result<()> {
    let body = message.encode();
    to.write_all(&wide(body.len()).to_le_bytes())?;
    to.write_all(&checksum(&body).to_le_bytes())?;
    to.write_all(&body)?;
    to.flush()
}

pub fn receive(from: &mut dyn Read) -> io::Result<Option<Message>> {
    let mut head = [0_u8; 16];
    if !filled(from, &mut head)? {
        return Ok(None);
    }
    let (length, sum) = head.split_at(8);
    let length = u64::from_le_bytes(<[u8; 8]>::try_from(length).unwrap_or_default());
    let sum = u64::from_le_bytes(<[u8; 8]>::try_from(sum).unwrap_or_default());
    if length > MOST_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a message larger than 256 MiB was announced"));
    }
    let mut body = vec![0_u8; far(length)];
    from.read_exact(&mut body)?;
    let decoded = Message::decode(&body).ok().filter(|_| checksum(&body) == sum);
    decoded.map(Some).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a message arrived damaged"))
}

fn filled(from: &mut dyn Read, head: &mut [u8]) -> io::Result<bool> {
    let mut got = 0;
    while let Some(rest) = head.get_mut(got..).filter(|rest| !rest.is_empty()) {
        match from.read(rest)? {
            0 if got == 0 => return Ok(false),
            0 => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "a message was cut off")),
            read => got += read,
        }
    }
    Ok(true)
}
