use std::borrow::Cow;
use std::io::Read;

use sift_core::formats::{Format, format};
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::message::SkippedFile;
use sift_proto::readout::{Body, MOST_READ_NAME, MOST_READOUTS, Readout};

use crate::archive::{Archive, ListedEntry};
use crate::blocks::Blocks;
use crate::fault::{ConvertFault, brief, guarded};
use crate::gzip;
use crate::input::Input;
use crate::kind::{Drawable, Holder, ReaderKind, Sole, single, spec};
use crate::mail::letter::{Enclosed, Letter};
use crate::mail::{eml, msg};
use crate::pdf::PdfLibrary;
use crate::tar::Tar;

const MOST_ENCLOSING: usize = 3;
const MOST_INSIDE: u64 = 64 << 20;
const MOST_UNFOLDED: u64 = 128 << 20;
const TOO_LARGE_INSIDE: &str = "is larger than 64 MiB: unpack it";
const TOO_DEEP: &str = "lies inside more than three archives: unpack it";
const TOO_MANY: &str = "holds more files than are read at once: unpack it";
const TOO_MUCH: &str = "holds more text than is read at once: unpack it";
const NO_PAGES: &str = "has no pages that can be drawn";
const NOT_HELD: &str = "does not hold the file whose pages were asked for: sync again";

pub struct Tour<'a> {
    pub skipped: &'a [SkippedFile],
    pub tell: &'a mut dyn FnMut(&str),
}

pub(crate) struct Paged<'a> {
    pub(crate) drawable: Drawable,
    pub(crate) bytes: Cow<'a, [u8]>,
}

struct Begun {
    readouts: usize,
    bytes: u64,
}

struct Under<'a> {
    path: &'a str,
    name: &'a str,
}

struct SoughtFile<'a> {
    path: &'a str,
    bytes: Option<Vec<u8>>,
}

struct Nest<'a, 'c> {
    readouts: Vec<Readout>,
    bytes: u64,
    pdf: &'a mut PdfLibrary,
    sought: Option<SoughtFile<'a>>,
    tour: Tour<'c>,
}

pub(crate) fn parse(
    name: &str,
    input: Input<'_>,
    pdf: &mut PdfLibrary,
    tour: Tour<'_>,
) -> Result<Vec<Readout>, ConvertFault> {
    let found =
        spec(name).ok_or_else(|| ConvertFault::Refused(format!("`{name}` is not a kind the converter reads")))?;
    match found.reader {
        ReaderKind::Sole(sole) => Ok(vec![single(sole, input, pdf)?]),
        ReaderKind::Holder(holder) => {
            let mut nest = Nest { readouts: Vec::new(), bytes: 0, pdf, sought: None, tour };
            nest.begin(holder, name, input)?;
            Ok(nest.readouts)
        }
    }
}

pub(crate) fn paged<'a>(
    name: &str,
    within: &str,
    input: Input<'a>,
    pdf: &mut PdfLibrary,
) -> Result<Paged<'a>, ConvertFault> {
    let reader = |path: &str| spec(path).map(|found| found.reader);
    let asked = if within.is_empty() { name } else { within };
    let Some(ReaderKind::Sole(Sole::Paged(drawable))) = reader(asked) else {
        return Err(ConvertFault::Refused(NO_PAGES.to_owned()));
    };
    if within.is_empty() {
        return Ok(Paged { drawable, bytes: input.whole()? });
    }
    let Some(ReaderKind::Holder(holder)) = reader(name) else {
        return Err(ConvertFault::Refused(NOT_HELD.to_owned()));
    };
    let sought = Some(SoughtFile { path: within, bytes: None });
    let mut nest = Nest { readouts: Vec::new(), bytes: 0, pdf, sought, tour: Tour { skipped: &[], tell: &mut |_| {} } };
    nest.begin(holder, name, input)?;
    let refused = nest.readouts.iter().find_map(|readout| refusal(readout, within)).unwrap_or(NOT_HELD).to_owned();
    let bytes = nest.sought.and_then(|found| found.bytes).ok_or(ConvertFault::Refused(refused))?;
    Ok(Paged { drawable, bytes: Cow::Owned(bytes) })
}

fn refusal<'a>(readout: &'a Readout, within: &str) -> Option<&'a str> {
    let Body::Refused(reason) = &readout.body else { return None };
    let holds = within.strip_prefix(&readout.name).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    holds.then_some(reason.as_str())
}

impl Nest<'_, '_> {
    fn enters(&mut self, path: &str) -> Result<bool, ConvertFault> {
        if !wanted(path) || self.sought.as_ref().is_some_and(|sought| !sought.path.starts_with(path)) {
            return Ok(false);
        }
        let skipped = self.tour.skipped.iter().find(|file| file.path == path);
        if let Some(file) = skipped {
            self.refuse(path, &file.reason)?;
        } else {
            (self.tour.tell)(path);
        }
        Ok(skipped.is_none())
    }

    fn begin(&mut self, holder: Holder, name: &str, input: Input<'_>) -> Result<(), ConvertFault> {
        match holder {
            Holder::Zip => self.unzip("", Archive::open(input)?, 1),
            Holder::Tar => self.untar("", Tar::new(input), 1)?.map_or(Ok(()), Err),
            Holder::Gzip => self.gunzip(&Under { path: "", name }, input, 1)?.map_or(Ok(()), Err),
            Holder::Eml => self.post("", eml::parse(&input.whole()?, wanted)?, &[], 1),
            Holder::Msg => {
                let bytes = input.whole()?;
                self.post("", msg::parse(&bytes, "", wanted)?, &bytes, 1)
            }
        }
    }

    fn unzip(&mut self, under: &str, mut archive: Archive<'_>, layer: usize) -> Result<(), ConvertFault> {
        let entries = archive.listed();
        let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
        self.hold(bare(under, Body::Blocks(listed(&names)?)))?;
        for entry in entries {
            let path = below(under, &entry.name);
            if !self.enters(&path)? {
                continue;
            }
            match unpacked(&mut archive, &entry) {
                Ok(bytes) => self.place(&path, bytes, layer)?,
                Err(fault) => self.refuse(&path, &fault)?,
            }
            (self.tour.tell)(under);
        }
        Ok(())
    }

    fn untar(
        &mut self,
        under: &str,
        mut tar: Tar<impl Read>,
        layer: usize,
    ) -> Result<Option<ConvertFault>, ConvertFault> {
        let begun = Begun { readouts: self.readouts.len(), bytes: self.bytes };
        self.hold(bare(under, Body::Blocks(Vec::new())))?;
        let mut names = Vec::new();
        while self.sought.as_ref().is_none_or(|sought| sought.bytes.is_none()) {
            let entry = match tar.entry() {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(fault) => return Ok(Some(undone(self, &begun, fault))),
            };
            let path = below(under, &entry.name);
            let most = if self.enters(&path)? { MOST_INSIDE } else { 0 };
            names.push(entry.name);
            match tar.held(entry.size, most) {
                Ok(Some(bytes)) if most > 0 => self.place(&path, bytes, layer)?,
                Ok(None) if most > 0 => self.refuse(&path, &TOO_LARGE_INSIDE)?,
                Ok(_) => continue,
                Err(fault) => return Ok(Some(undone(self, &begun, fault))),
            }
            (self.tour.tell)(under);
        }
        list(self, &begun, &names)?;
        Ok(None)
    }

    fn gunzip(
        &mut self,
        under: &Under<'_>,
        source: impl Read,
        layer: usize,
    ) -> Result<Option<ConvertFault>, ConvertFault> {
        let inner = gzip::inner(under.name);
        let stream = gzip::unpacked(source);
        if gzip::holds_tar(&inner) {
            return self.untar(under.path, Tar::new(stream), layer);
        }
        let begun = Begun { readouts: self.readouts.len(), bytes: self.bytes };
        let path = below(under.path, &inner);
        self.hold(bare(under.path, Body::Blocks(listed(&[inner])?)))?;
        if !self.enters(&path)? {
            return Ok(None);
        }
        match gzip::whole(stream, MOST_INSIDE) {
            Ok(Some(bytes)) => self.place(&path, bytes, layer)?,
            Ok(None) => self.refuse(&path, &TOO_LARGE_INSIDE)?,
            Err(fault) => return Ok(Some(undone(self, &begun, fault))),
        }
        (self.tour.tell)(under.path);
        Ok(None)
    }

    fn post(&mut self, under: &str, letter: Letter, source: &[u8], layer: usize) -> Result<(), ConvertFault> {
        self.hold(Readout { fields: letter.fields(), ..bare(under, Body::Blocks(letter.blocks())) })?;
        for enclosure in letter.enclosed {
            let path = below(under, &enclosure.name);
            if !self.enters(&path)? {
                continue;
            }
            match enclosure.held {
                Enclosed::Bytes(bytes) => self.place(&path, bytes, layer)?,
                Enclosed::Unread => {}
                Enclosed::Message(_) if layer >= MOST_ENCLOSING => self.refuse(&path, &TOO_DEEP)?,
                Enclosed::Message(storage) => match msg::parse(source, &storage, wanted) {
                    Ok(inner) => self.post(&path, inner, source, layer.saturating_add(1))?,
                    Err(fault) => self.refuse(&path, &fault)?,
                },
            }
            (self.tour.tell)(under);
        }
        Ok(())
    }

    fn place(&mut self, path: &str, bytes: Vec<u8>, layer: usize) -> Result<(), ConvertFault> {
        if let Some(sought) = self.sought.as_mut().filter(|sought| sought.path == path) {
            sought.bytes = Some(bytes);
            return Ok(());
        }
        match spec(path).map(|found| found.reader) {
            Some(ReaderKind::Sole(sole)) => match guarded(|| single(sole, Input::held(&bytes), self.pdf)) {
                Ok(read) => {
                    let source = Some(ContentHash::of(&bytes));
                    self.hold(Readout { name: path.to_owned(), source, ..read })
                }
                Err(fault) => self.refuse(path, &fault),
            },
            Some(ReaderKind::Holder(_)) if layer >= MOST_ENCLOSING => self.refuse(path, &TOO_DEEP),
            Some(ReaderKind::Holder(holder)) => self.open(path, holder, &bytes, layer.saturating_add(1)),
            None => self.hold(bare(path, Body::Raw(bytes))),
        }
    }

    fn open(&mut self, path: &str, holder: Holder, bytes: &[u8], layer: usize) -> Result<(), ConvertFault> {
        match holder {
            Holder::Zip => match Archive::open(Input::held(bytes)) {
                Ok(archive) => self.unzip(path, archive, layer),
                Err(fault) => self.refuse(path, &fault),
            },
            Holder::Tar => {
                let torn = self.untar(path, Tar::new(bytes), layer)?;
                torn.map_or(Ok(()), |fault| self.refuse(path, &fault))
            }
            Holder::Gzip => {
                let torn = self.gunzip(&Under { path, name: path }, bytes, layer)?;
                torn.map_or(Ok(()), |fault| self.refuse(path, &fault))
            }
            Holder::Eml => match eml::parse(bytes, wanted) {
                Ok(letter) => self.post(path, letter, &[], layer),
                Err(fault) => self.refuse(path, &fault),
            },
            Holder::Msg => match msg::parse(bytes, "", wanted) {
                Ok(letter) => self.post(path, letter, bytes, layer),
                Err(fault) => self.refuse(path, &fault),
            },
        }
    }

    fn refuse(&mut self, path: &str, reason: &dyn std::fmt::Display) -> Result<(), ConvertFault> {
        self.hold(bare(path, Body::Refused(brief(&reason.to_string()))))
    }

    fn hold(&mut self, readout: Readout) -> Result<(), ConvertFault> {
        let size = match &readout.body {
            Body::Blocks(blocks) => blocks.iter().map(|piece| wide(piece.text.len())).sum(),
            Body::Raw(bytes) => wide(bytes.len()),
            Body::Refused(reason) => wide(reason.len()),
        };
        self.bytes = self.bytes.saturating_add(size);
        if self.bytes > MOST_UNFOLDED {
            return Err(ConvertFault::Refused(TOO_MUCH.to_owned()));
        }
        if wide(self.readouts.len()) >= MOST_READOUTS {
            return Err(ConvertFault::Refused(TOO_MANY.to_owned()));
        }
        self.readouts.push(readout);
        Ok(())
    }
}

fn bare(path: &str, body: Body) -> Readout {
    Readout { name: path.to_owned(), fields: Vec::new(), body, to_read: Vec::new(), source: None }
}

fn undone(nest: &mut Nest<'_, '_>, begun: &Begun, fault: ConvertFault) -> ConvertFault {
    nest.readouts.truncate(begun.readouts);
    nest.bytes = begun.bytes;
    fault
}

fn list(nest: &mut Nest<'_, '_>, begun: &Begun, names: &[String]) -> Result<(), ConvertFault> {
    let listing = listed(names)?;
    let size: u64 = listing.iter().map(|piece| wide(piece.text.len())).sum();
    nest.bytes = nest.bytes.saturating_add(size);
    if nest.bytes > MOST_UNFOLDED {
        return Err(ConvertFault::Refused(TOO_MUCH.to_owned()));
    }
    let Some(own) = nest.readouts.get_mut(begun.readouts) else { return Ok(()) };
    own.body = Body::Blocks(listing);
    Ok(())
}

fn below(under: &str, name: &str) -> String {
    if under.is_empty() { name.to_owned() } else { format!("{under}/{name}") }
}

fn wanted(path: &str) -> bool {
    let read = spec(path).is_some() || matches!(format(path), Some(Format::Plain | Format::Markdown));
    read && wide(path.len()) <= MOST_READ_NAME
}

fn listed(names: &[String]) -> Result<Vec<Piece>, ConvertFault> {
    let mut listing = Blocks::default();
    for name in names {
        listing.add(Kind::Item, name)?;
    }
    Ok(listing.finish())
}

fn unpacked(archive: &mut Archive<'_>, listed: &ListedEntry) -> Result<Vec<u8>, ConvertFault> {
    let mut entry = archive.held(listed)?;
    if entry.size() > MOST_INSIDE {
        return Err(ConvertFault::Refused(TOO_LARGE_INSIDE.to_owned()));
    }
    let mut bytes = Vec::new();
    let read = entry.read_to_end(&mut bytes);
    read.map_err(|error| ConvertFault::Refused(format!("cannot be unpacked: {error}")))?;
    Ok(bytes)
}
