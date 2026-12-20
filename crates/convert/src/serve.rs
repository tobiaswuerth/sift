use std::io::{self, Read, Write};

use sift_proto::block::fits;
use sift_proto::message::Message;
use sift_proto::stream::{receive, send};

use crate::kind;

const UNREAD: &str = "only convert is answered";
const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";

pub fn serve(from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    while let Some(message) = receive(from)? {
        match message {
            Message::Convert { call, name, bytes } => {
                let answer = answered(call.id, &name, &bytes);
                send(to, &answer)?;
            }
            Message::Bye => return Ok(()),
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Encode { .. }
            | Message::Vectors { .. }
            | Message::Rank { .. }
            | Message::Scores { .. }
            | Message::Failed { .. }
            | Message::Blocks { .. } => {
                send(to, &Message::Failed { id: 0, reason: UNREAD.to_owned() })?;
            }
        }
    }
    Ok(())
}

#[must_use]
pub(crate) fn answered(id: u64, name: &str, bytes: &[u8]) -> Message {
    match kind::parse(name, bytes) {
        Ok(blocks) if fits(&blocks) => Message::Blocks { id, blocks },
        Ok(_) => Message::Failed { id, reason: OVERSIZE.to_owned() },
        Err(fault) => Message::Failed { id, reason: fault.to_string() },
    }
}
