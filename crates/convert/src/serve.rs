use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::path::Path;

use sift_proto::message::{Message, Sent, SkippedFile};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::{Readout, sound};
use sift_proto::stream::{receive, send};

use crate::blocks::OVERSIZE;
use crate::drawing::GivePage;
use crate::fault::{ConvertFault, brief, guarded};
use crate::input::Input;
use crate::kind::Drawable;
use crate::nested::{self, Paged, Tour};
use crate::pdf::PdfLibrary;
use crate::picture;

const UNREAD: &str = "only convert and draw are answered";

pub trait Readers {
    fn read(&mut self, name: &str, sent: &Sent, tour: Tour<'_>) -> Result<Vec<Readout>, ConvertFault>;
    fn draw(
        &mut self,
        name: &str,
        sent: &Sent,
        wanted: &PagesWanted,
        give: &mut GivePage<'_>,
    ) -> Result<(), ConvertFault>;
}

struct ReadCall {
    id: u64,
    name: String,
    sent: Sent,
    skipped: Vec<SkippedFile>,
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
    fn read(&mut self, name: &str, sent: &Sent, tour: Tour<'_>) -> Result<Vec<Readout>, ConvertFault> {
        match sent {
            Sent::Bytes(bytes) => nested::parse(name, Input::held(bytes), self.pdf, tour),
            Sent::Path { path, size } => {
                Input::named(Path::new(path), *size, |input| nested::parse(name, input, self.pdf, tour))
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
        let Paged { drawable, bytes } = match sent {
            Sent::Bytes(bytes) => nested::paged(name, &wanted.within, Input::held(bytes), self.pdf),
            Sent::Path { path, size } => {
                Input::named(Path::new(path), *size, |input| nested::paged(name, &wanted.within, input, self.pdf))
            }
        }?;
        match drawable {
            Drawable::Pdf => self.pdf.draw(&bytes, wanted, give),
            Drawable::Picture => picture::draw(&bytes, wanted, give),
        }
    }
}

pub fn serve(from: &mut dyn Read, to: &mut dyn Write) -> io::Result<()> {
    serve_with(from, to, &mut PdfLibrary::at(None))
}

pub fn serve_with(from: &mut dyn Read, to: &mut dyn Write, pdf: &mut PdfLibrary) -> io::Result<()> {
    serve_by(from, to, &mut Own { pdf })
}

pub fn serve_by(from: &mut dyn Read, to: &mut dyn Write, readers: &mut dyn Readers) -> io::Result<()> {
    while let Some(message) = receive(from)? {
        match message {
            Message::Convert { call, name, sent, skipped } => {
                read(to, readers, &ReadCall { id: call.id, name, sent, skipped })?;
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
            | Message::Reading { .. }
            | Message::Readouts { .. }
            | Message::Drawn { .. }
            | Message::Undrawn { .. } => {
                send(to, &Message::Failed { id: 0, reason: UNREAD.to_owned() })?;
            }
        }
    }
    Ok(())
}

fn read(to: &mut dyn Write, readers: &mut dyn Readers, asked: &ReadCall) -> io::Result<()> {
    let ReadCall { id, name, sent, skipped } = asked;
    let mut told = Ok(());
    let mut tell = |path: &str| {
        if told.is_ok() {
            told = send(to, &Message::Reading { id: *id, path: path.to_owned() });
        }
    };
    let read = guarded(|| readers.read(name, sent, Tour { skipped, tell: &mut tell }));
    told?;
    send(to, &answered(*id, read))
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
