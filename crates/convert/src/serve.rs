use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use sift_proto::message::{Message, Sent};
use sift_proto::readout::{Readout, sound};
use sift_proto::stream::{receive, send};
use sift_sched::pool::broke;

use crate::fault::ConvertFault;
use crate::input::Input;
use crate::nested;
use crate::pdf::PdfLibrary;

const UNREAD: &str = "only convert is answered";
const BROKE: &str = "the reader broke on this file and left it out";
const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";

pub trait Readers {
    fn read(&mut self, name: &str, sent: &Sent) -> Result<Vec<Readout>, ConvertFault>;
}

struct Own<'a> {
    pdf: &'a mut PdfLibrary,
}

impl Readers for Own<'_> {
    fn read(&mut self, name: &str, sent: &Sent) -> Result<Vec<Readout>, ConvertFault> {
        match sent {
            Sent::Bytes(bytes) => nested::parse(name, Input::held(bytes), self.pdf),
            Sent::Path { path, size } => {
                Input::named(Path::new(path), *size, |input| nested::parse(name, input, self.pdf))
            }
        }
    }
}

pub fn serve(from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    serve_with(from, to, &mut PdfLibrary::at(None))
}

pub fn serve_with(from: &mut dyn Read, to: &mut dyn Write, pdf: &mut PdfLibrary) -> io::Result<()> {
    serve_by(from, to, &mut Own { pdf })
}

fn guarded(readers: &mut dyn Readers, name: &str, sent: &Sent) -> Result<Vec<Readout>, ConvertFault> {
    let read = catch_unwind(AssertUnwindSafe(|| readers.read(name, sent)));
    read.unwrap_or_else(|payload| Err(ConvertFault::Refused(format!("{BROKE}: {}", broke(payload.as_ref())))))
}

pub fn serve_by(from: &mut dyn Read, to: &mut dyn Write, readers: &mut dyn Readers) -> io::Result<()> {
    while let Some(message) = receive(from)? {
        match message {
            Message::Convert { call, name, sent } => send(to, &answered(call.id, guarded(readers, &name, &sent)))?,
            Message::Bye => return Ok(()),
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Encode { .. }
            | Message::Vectors { .. }
            | Message::Rank { .. }
            | Message::Scores { .. }
            | Message::Failed { .. }
            | Message::Refused { .. }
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
