use std::io::{self, Read, Write};
use std::path::Path;

use sift_proto::message::{Message, Sent};
use sift_proto::readout::{Readout, sound};
use sift_proto::stream::{receive, send};

use crate::fault::ConvertFault;
use crate::input::Input;
use crate::nested;
use crate::pdf::PdfLibrary;

const UNREAD: &str = "only convert is answered";
const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";

pub fn serve(from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    serve_with(from, to, &mut PdfLibrary::at(None))
}

pub fn serve_with(from: &mut dyn Read, to: &mut dyn Write, pdf: &mut PdfLibrary) -> io::Result<()> {
    while let Some(message) = receive(from)? {
        match message {
            Message::Convert { call, name, sent } => {
                let read = match &sent {
                    Sent::Bytes(bytes) => nested::parse(&name, Input::held(bytes), pdf),
                    Sent::Path { path, size } => {
                        Input::named(Path::new(path), *size, |input| nested::parse(&name, input, pdf))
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
            | Message::Readouts { .. } => {
                send(to, &Message::Failed { id: 0, reason: UNREAD.to_owned() })?;
            }
        }
    }
    Ok(())
}

fn answered(id: u64, read: Result<Vec<Readout>, ConvertFault>) -> Message {
    match read {
        Ok(readouts) if sound(&readouts) => Message::Readouts { id, readouts },
        Ok(_) => Message::Failed { id, reason: OVERSIZE.to_owned() },
        Err(fault) => Message::Failed { id, reason: fault.to_string() },
    }
}
