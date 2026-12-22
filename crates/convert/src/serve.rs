use std::io::{self, Read, Write};
use std::path::Path;

use sift_proto::block::{Piece, fits};
use sift_proto::message::{Message, Sent};
use sift_proto::stream::{receive, send};

use crate::fault::ConvertFault;
use crate::input::Input;
use crate::kind;

const UNREAD: &str = "only convert is answered";
const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";

pub fn serve(from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    while let Some(message) = receive(from)? {
        match message {
            Message::Convert { call, name, sent } => {
                let read = match &sent {
                    Sent::Bytes(bytes) => kind::parse(&name, Input::held(bytes)),
                    Sent::Path { path, size } => {
                        Input::named(Path::new(path), *size, |input| kind::parse(&name, input))
                    }
                };
                send(to, &answered(call.id, read))?;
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

fn answered(id: u64, read: Result<Vec<Piece>, ConvertFault>) -> Message {
    match read {
        Ok(blocks) if fits(&blocks) => Message::Blocks { id, blocks },
        Ok(_) => Message::Failed { id, reason: OVERSIZE.to_owned() },
        Err(fault) => Message::Failed { id, reason: fault.to_string() },
    }
}
