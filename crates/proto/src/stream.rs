use std::io::{self, Read, Write};

use sift_core::hash::checksum;
use sift_core::num::{far, wide};

use crate::message::Message;

pub const MOST_MESSAGE: u64 = 256 << 20;

const DAMAGED: &str = "a message arrived damaged";
const CUT_OFF: &str = "a message was cut off";

pub fn send(to: &mut dyn Write, message: &Message) -> io::Result<()> {
    let body = message.encode();
    to.write_all(&wide(body.len()).to_le_bytes())?;
    to.write_all(&checksum(&body).to_le_bytes())?;
    to.write_all(&body)?;
    to.flush()
}

pub fn receive(from: &mut dyn Read) -> io::Result<Option<Message>> {
    let mut length = [0_u8; 8];
    if !filled(from, &mut length)? {
        return Ok(None);
    }
    let mut sum = [0_u8; 8];
    if !filled(from, &mut sum)? {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, CUT_OFF));
    }
    let length = u64::from_le_bytes(length);
    if length > MOST_MESSAGE {
        let said = format!("a message larger than {} MiB was announced", MOST_MESSAGE >> 20);
        return Err(io::Error::new(io::ErrorKind::InvalidData, said));
    }
    let mut body = vec![0_u8; far(length)];
    from.read_exact(&mut body)?;
    if checksum(&body) != u64::from_le_bytes(sum) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, DAMAGED));
    }
    Message::decode(&body)
        .map(Some)
        .map_err(|cause| io::Error::new(io::ErrorKind::InvalidData, format!("{DAMAGED}: {cause}")))
}

fn filled(from: &mut dyn Read, head: &mut [u8]) -> io::Result<bool> {
    let whole = head.len();
    let mut rest = head;
    while !rest.is_empty() {
        let read = from.read(rest)?;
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
