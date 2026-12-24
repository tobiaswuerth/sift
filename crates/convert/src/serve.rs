use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::slice::from_ref;

use sift_core::page::PageView;
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::message::{Message, Sent};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::{Body, Readout, sound};
use sift_proto::stream::{receive, send};

use crate::blocks::OVERSIZE;
use crate::drawing::GivePage;
use crate::fault::{ConvertFault, brief, guarded};
use crate::input::Input;
use crate::kind::Drawable;
use crate::nested::{self, PageSought, Paged};
use crate::pdf::PdfLibrary;
use crate::picture;
use crate::tour::{Tour, bare};

const UNREAD: &str = "only convert and draw are answered";

pub struct DrawAsked<'a> {
    pub name: &'a str,
    pub sent: &'a Sent,
    pub wanted: &'a PagesWanted,
    pub alive: &'a mut dyn FnMut(),
}

pub trait Readers {
    fn read(&mut self, name: &str, sent: &Sent, tour: Tour<'_>) -> Result<Vec<Readout>, ConvertFault>;
    fn draw(&mut self, asked: DrawAsked<'_>, give: &mut GivePage<'_>) -> Result<(), ConvertFault>;
}

struct ReadCall {
    id: u64,
    name: String,
    sent: Sent,
    terms: ReadTerms,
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

    fn draw(&mut self, asked: DrawAsked<'_>, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
        let DrawAsked { name, sent, wanted, alive } = asked;
        let sought = PageSought { name, within: &wanted.within };
        let Paged { drawable, bytes } = match sent {
            Sent::Bytes(bytes) => nested::paged(sought, Input::held(bytes), self.pdf, alive),
            Sent::Path { path, size } => {
                Input::named(Path::new(path), *size, |input| nested::paged(sought, input, self.pdf, alive))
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
            Message::Convert { call, name, sent, terms } => {
                read(to, readers, &ReadCall { id: call.id, name, sent, terms })?;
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
            | Message::Part { .. }
            | Message::Readouts { .. }
            | Message::Drawn { .. }
            | Message::Undrawn { .. }
            | Message::Page(_) => {
                send(to, &Message::Failed { id: 0, reason: UNREAD.to_owned() })?;
            }
        }
    }
    Ok(())
}

fn read(to: &mut dyn Write, readers: &mut dyn Readers, asked: &ReadCall) -> io::Result<()> {
    let ReadCall { id, name, sent, terms } = asked;
    let mut told = Ok(());
    let mut tell = |message: Message| {
        if told.is_ok() {
            told = send(to, &bounded(message));
        }
    };
    let read = guarded(|| readers.read(name, sent, Tour { id: *id, terms, tell: &mut tell }));
    told?;
    send(to, &answered(*id, read))
}

struct PageLine<'a> {
    to: &'a mut dyn Write,
    told: io::Result<()>,
}

impl PageLine<'_> {
    fn tell(&mut self, answer: &Message) {
        if self.told.is_ok() {
            self.told = send(self.to, answer);
        }
    }
}

fn draw(to: &mut dyn Write, readers: &mut dyn Readers, asked: &DrawCall) -> io::Result<()> {
    let DrawCall { id, name, sent, wanted } = asked;
    let line = RefCell::new(PageLine { to, told: Ok(()) });
    let mut give = |view: &PageView, page: Result<DrawnPage, ConvertFault>| {
        let (number, part) = (view.page, view.part);
        let answer = match page {
            Ok(page) => Message::Drawn { id: *id, page: DrawnPage { number, part, ..page } },
            Err(fault) => Message::Undrawn { id: *id, number, part, reason: brief(&fault.to_string()) },
        };
        line.borrow_mut().tell(&answer);
        if line.borrow().told.is_ok() { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
    };
    let sign = Message::Reading { id: *id, path: String::new(), place: InnerPlace::default() };
    let mut alive = || line.borrow_mut().tell(&sign);
    let drawn = guarded(|| readers.draw(DrawAsked { name, sent, wanted, alive: &mut alive }, &mut give));
    let line = line.into_inner();
    line.told?;
    match drawn {
        Ok(()) => Ok(()),
        Err(fault) => send(line.to, &declined(*id, &fault)),
    }
}

fn bounded(message: Message) -> Message {
    if let Message::Part { id, place, readout } = &message
        && !sound(from_ref(readout))
    {
        let refused = bare(&readout.name, Body::Refused(OVERSIZE.to_owned()));
        return Message::Part { id: *id, place: place.clone(), readout: refused };
    }
    message
}

fn answered(id: u64, read: Result<Vec<Readout>, ConvertFault>) -> Message {
    match read {
        Ok(readouts) if sound(&readouts) => Message::Readouts { id, readouts },
        Ok(_) => Message::Refused { id, reason: OVERSIZE.to_owned() },
        Err(fault) => declined(id, &fault),
    }
}

fn declined(id: u64, fault: &ConvertFault) -> Message {
    let reason = brief(&fault.to_string());
    if matches!(fault, ConvertFault::Refused(_)) {
        Message::Refused { id, reason }
    } else {
        Message::Failed { id, reason }
    }
}
