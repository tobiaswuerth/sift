use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use sift_proto::message::{Message, Sent};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::{Readout, sound};
use sift_proto::stream::{receive, send};
use sift_sched::pool::broke;

use crate::blocks::OVERSIZE;
use crate::drawing::GivePage;
use crate::fault::{ConvertFault, brief};
use crate::input::Input;
use crate::nested;
use crate::pdf::PdfLibrary;

const UNREAD: &str = "only convert and draw are answered";
const BROKE: &str = "the reader broke on this file and left it out";

pub trait Readers {
    fn read(&mut self, name: &str, sent: &Sent) -> Result<Vec<Readout>, ConvertFault>;
    fn draw(
        &mut self,
        name: &str,
        sent: &Sent,
        wanted: &PagesWanted,
        give: &mut GivePage<'_>,
    ) -> Result<(), ConvertFault>;
}

struct DrawCall {
    id: u64,
    name: String,
    sent: Sent,
    wanted: PagesWanted,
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

    fn draw(
        &mut self,
        name: &str,
        sent: &Sent,
        wanted: &PagesWanted,
        give: &mut GivePage<'_>,
    ) -> Result<(), ConvertFault> {
        let bytes = match sent {
            Sent::Bytes(bytes) => nested::paged(name, &wanted.within, Input::held(bytes), self.pdf),
            Sent::Path { path, size } => {
                Input::named(Path::new(path), *size, |input| nested::paged(name, &wanted.within, input, self.pdf))
            }
        }?;
        self.pdf.draw(&bytes, wanted, give)
    }
}

pub fn serve(from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    serve_with(from, to, &mut PdfLibrary::at(None))
}

pub fn serve_with(from: &mut dyn Read, to: &mut dyn Write, pdf: &mut PdfLibrary) -> io::Result<()> {
    serve_by(from, to, &mut Own { pdf })
}

fn guarded<T>(work: impl FnOnce() -> Result<T, ConvertFault>) -> Result<T, ConvertFault> {
    let done = catch_unwind(AssertUnwindSafe(work));
    done.unwrap_or_else(|payload| Err(ConvertFault::Refused(format!("{BROKE}: {}", broke(payload.as_ref())))))
}

pub fn serve_by(from: &mut dyn Read, to: &mut dyn Write, readers: &mut dyn Readers) -> io::Result<()> {
    while let Some(message) = receive(from)? {
        match message {
            Message::Convert { call, name, sent } => {
                send(to, &answered(call.id, guarded(|| readers.read(&name, &sent))))?;
            }
            Message::Draw { call, name, sent, wanted } => {
                draw(to, readers, &DrawCall { id: call.id, name, sent, wanted })?;
            }
            Message::Bye => return Ok(()),
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Encode { .. }
            | Message::Vectors { .. }
            | Message::Rank { .. }
            | Message::Scores { .. }
            | Message::Failed { .. }
            | Message::Refused { .. }
            | Message::Readouts { .. }
            | Message::Drawn { .. }
            | Message::Undrawn { .. } => {
                send(to, &Message::Failed { id: 0, reason: UNREAD.to_owned() })?;
            }
        }
    }
    Ok(())
}

fn draw(to: &mut dyn Write, readers: &mut dyn Readers, asked: &DrawCall) -> io::Result<()> {
    let DrawCall { id, name, sent, wanted } = asked;
    let mut told = Ok(());
    let mut give = |number: u32, page: Result<DrawnPage, ConvertFault>| {
        let answer = match page {
            Ok(page) => Message::Drawn { id: *id, page },
            Err(fault) => Message::Undrawn { id: *id, number, reason: brief(&fault.to_string()) },
        };
        told = send(to, &answer);
        if told.is_ok() { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
    };
    let drawn = guarded(|| readers.draw(name, sent, wanted, &mut give));
    told?;
    match drawn {
        Ok(()) => Ok(()),
        Err(fault) => send(to, &Message::Failed { id: *id, reason: fault.to_string() }),
    }
}

fn answered(id: u64, read: Result<Vec<Readout>, ConvertFault>) -> Message {
    match read {
        Ok(readouts) if sound(&readouts) => Message::Readouts { id, readouts },
        Ok(_) => Message::Failed { id, reason: OVERSIZE.to_owned() },
        Err(fault) => Message::Failed { id, reason: fault.to_string() },
    }
}
