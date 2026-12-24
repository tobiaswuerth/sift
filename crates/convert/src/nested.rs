use std::borrow::Cow;
use std::io::Read;

use sift_core::formats::{Format, format};
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::message::Message;
use sift_proto::readout::{Body, MOST_READ_NAME, Readout};

use crate::archive::{Archive, ListedEntry, enclosed, outside};
use crate::blocks::Blocks;
use crate::fault::{ConvertFault, guarded};
use crate::gzip;
use crate::input::Input;
use crate::kind::{Drawable, Holder, OfficeFamily, ReaderKind, Sole, kind, single, spec};
use crate::mail::letter::{Enclosed, Letter};
use crate::mail::{eml, msg};
use crate::office::illustrations::Illustrated;
use crate::pdf::PdfLibrary;
use crate::picture;
use crate::tar::{Tar, TarStep};
use crate::tour::{Enclosing, InnerFile, Tour, bare};

const MOST_ENCLOSING: usize = 3;
const MOST_INSIDE: u64 = 64 << 20;
const TOO_LARGE_INSIDE: &str = "is larger than 64 MiB: unpack it";
const TOO_DEEP: &str = "lies inside more than three archives: unpack it";
const NO_PAGES: &str = "has no pages that can be drawn";
const NOT_HELD: &str = "does not hold the file whose pages were asked for: sync again";

pub(crate) struct Paged<'a> {
    pub(crate) drawable: Drawable,
    pub(crate) bytes: Cow<'a, [u8]>,
}

struct SoughtFile<'a> {
    path: &'a str,
    bytes: Option<Vec<u8>>,
}

struct Nest<'a, 'c> {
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
            let whole = Enclosing { path: "", name, place: &InnerPlace::default(), layer: 1 };
            Nest { pdf, sought: None, tour }.unfold(holder, &whole, input)?;
            Ok(Vec::new())
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PageSought<'a> {
    pub(crate) name: &'a str,
    pub(crate) within: &'a str,
}

pub(crate) fn paged<'a>(
    sought: PageSought<'_>,
    input: Input<'a>,
    pdf: &mut PdfLibrary,
    alive: &mut dyn FnMut(),
) -> Result<Paged<'a>, ConvertFault> {
    let PageSought { name, within } = sought;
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
    let mut refused = None;
    let mut tell = |message: Message| {
        if let Message::Part { readout, .. } = &message {
            refused = refused.take().or_else(|| refusal(readout, within));
        } else {
            alive();
        }
    };
    let looked_for = Some(SoughtFile { path: within, bytes: None });
    let mut nest =
        Nest { pdf, sought: looked_for, tour: Tour { id: 0, terms: &ReadTerms::default(), tell: &mut tell } };
    nest.unfold(holder, &Enclosing { path: "", name, place: &InnerPlace::default(), layer: 1 }, input)?;
    let found = nest.sought.and_then(|found| found.bytes);
    let bytes = found.ok_or_else(|| ConvertFault::Refused(refused.unwrap_or_else(|| NOT_HELD.to_owned())))?;
    Ok(Paged { drawable, bytes: Cow::Owned(bytes) })
}

fn refusal(readout: &Readout, within: &str) -> Option<String> {
    let Body::Refused(reason) = &readout.body else { return None };
    let holds = within.strip_prefix(&readout.name).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    holds.then(|| reason.clone())
}

impl Nest<'_, '_> {
    fn enters(&mut self, inner: &InnerFile) -> bool {
        let ReadTerms { after, unread } = self.tour.terms;
        let enters = wanted(&inner.path)
            && !unread.iter().any(|family| is_of(&inner.path, family))
            && !inner.place.done_by(after)
            && !self.found()
            && self.sought.as_ref().is_none_or(|sought| sought.path.starts_with(&inner.path));
        if enters {
            self.tour.enter(inner);
        }
        enters
    }

    fn found(&self) -> bool {
        self.sought.as_ref().is_some_and(|sought| sought.bytes.is_some())
    }

    fn unfold(&mut self, holder: Holder, under: &Enclosing<'_>, input: Input<'_>) -> Result<(), ConvertFault> {
        match holder {
            Holder::Office(office) => self.illustrate(office, under, input, None)?,
            Holder::Zip => self.unzip(under, Archive::open(input)?)?,
            Holder::Tar => self.untar(under, Tar::new(input))?,
            Holder::Gzip => self.gunzip(under, input)?,
            Holder::Eml => self.post(under, eml::parse(&input.whole()?, wanted)?, &[]),
            Holder::Msg => {
                let bytes = input.whole()?;
                self.post(under, msg::parse(&bytes, "", wanted)?, &bytes);
            }
        }
        Ok(())
    }

    fn illustrate(
        &mut self,
        office: OfficeFamily,
        under: &Enclosing<'_>,
        input: Input<'_>,
        source: Option<ContentHash>,
    ) -> Result<(), ConvertFault> {
        if self.sought.is_some() {
            return self.unzip(under, Archive::open(input)?);
        }
        let Illustrated { blocks, pictures, package } = guarded(|| office.read(input))?;
        self.tour.introduce(under, Readout { source, ..Readout::of(blocks) });
        let Some(mut package) = package else { return Ok(()) };
        for (step, part) in (1..).zip(pictures.parts()) {
            let listed = package.find(part);
            let inner = under.inner(step, listed.as_ref().map_or(part, |entry| entry.name.as_str()));
            if !self.enters(&inner) {
                continue;
            }
            match listed.ok_or_else(|| unheld(part)).and_then(|entry| unpacked(&mut package, &entry)) {
                Ok(bytes) if picture::is_small(&bytes) => {}
                Ok(bytes) => self.place(&inner, bytes, under.layer),
                Err(fault) => self.tour.leave_out(&inner, &fault),
            }
            self.tour.return_to(under);
        }
        Ok(())
    }

    fn unzip(&mut self, under: &Enclosing<'_>, mut archive: Archive<'_>) -> Result<(), ConvertFault> {
        let entries = archive.listed();
        let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
        self.tour.introduce(under, Readout::of(listed(&names)?));
        for (step, entry) in (1..).zip(entries) {
            let inner = under.inner(step, &entry.name);
            if !self.enters(&inner) {
                continue;
            }
            let held = if enclosed(&entry.name) { unpacked(&mut archive, &entry) } else { Err(outside(&entry.name)) };
            match held {
                Ok(bytes) => self.place(&inner, bytes, under.layer),
                Err(fault) => self.tour.leave_out(&inner, &fault),
            }
            self.tour.return_to(under);
        }
        Ok(())
    }

    fn untar(&mut self, under: &Enclosing<'_>, mut tar: Tar<impl Read>) -> Result<(), ConvertFault> {
        let (mut listing, mut step) = (Blocks::default(), 0_u32);
        while !self.found() {
            let entry = match tar.step()? {
                TarStep::Entry(entry) => entry,
                TarStep::Passing => {
                    self.tour.return_to(under);
                    continue;
                }
                TarStep::End => break,
            };
            step = step.saturating_add(1);
            listing.add(Kind::Item, &entry.name)?;
            let inner = under.inner(step, &entry.name);
            let entered = self.enters(&inner);
            let held = tar.held(entry.size, if entered { MOST_INSIDE } else { 0 })?;
            if !entered {
                continue;
            }
            match held {
                _ if !enclosed(&entry.name) => self.tour.leave_out(&inner, &outside(&entry.name)),
                Some(bytes) => self.place(&inner, bytes, under.layer),
                None => self.tour.leave_out(&inner, &too_large()),
            }
            self.tour.return_to(under);
        }
        self.tour.describe(under, Readout::of(listing.finish()));
        Ok(())
    }

    fn gunzip(&mut self, under: &Enclosing<'_>, source: impl Read) -> Result<(), ConvertFault> {
        let name = gzip::inner(under.name);
        let stream = gzip::unpacked(source);
        if gzip::holds_tar(&name) {
            return self.untar(under, Tar::new(stream));
        }
        let inner = under.inner(1, &name);
        if self.enters(&inner) {
            match gzip::whole(stream, MOST_INSIDE)? {
                Some(bytes) => self.place(&inner, bytes, under.layer),
                None => self.tour.leave_out(&inner, &too_large()),
            }
            self.tour.return_to(under);
        }
        self.tour.describe(under, Readout::of(listed(&[name])?));
        Ok(())
    }

    fn post(&mut self, under: &Enclosing<'_>, letter: Letter, source: &[u8]) {
        self.tour.introduce(under, Readout { fields: letter.fields(), ..Readout::of(letter.blocks()) });
        for (step, enclosure) in (1..).zip(letter.enclosed) {
            let inner = under.inner(step, &enclosure.name);
            if !self.enters(&inner) {
                continue;
            }
            match enclosure.held {
                Enclosed::Bytes(bytes) => self.place(&inner, bytes, under.layer),
                Enclosed::Unread => {}
                Enclosed::Message(storage) => self.forward(&inner, under.layer, &storage, source),
            }
            self.tour.return_to(under);
        }
    }

    fn forward(&mut self, inner: &InnerFile, layer: usize, storage: &str, source: &[u8]) {
        if layer >= MOST_ENCLOSING {
            return self.tour.leave_out(inner, &too_deep());
        }
        match msg::parse(source, storage, wanted) {
            Ok(letter) => self.post(&inner.holding(layer), letter, source),
            Err(fault) => self.tour.leave_out(inner, &fault),
        }
    }

    fn place(&mut self, inner: &InnerFile, bytes: Vec<u8>, layer: usize) {
        if let Some(sought) = self.sought.as_mut().filter(|sought| sought.path == inner.path) {
            sought.bytes = Some(bytes);
            return;
        }
        let input = Input::held(&bytes);
        let read = match spec(&inner.path).map(|found| found.reader) {
            Some(ReaderKind::Sole(sole)) => guarded(|| single(sole, input, self.pdf))
                .map(|read| self.tour.give(inner, Readout { source: Some(ContentHash::of(&bytes)), ..read })),
            Some(ReaderKind::Holder(Holder::Office(_))) if layer > MOST_ENCLOSING => Err(too_deep()),
            Some(ReaderKind::Holder(Holder::Office(office))) => {
                self.illustrate(office, &inner.holding(layer), input, Some(ContentHash::of(&bytes)))
            }
            Some(ReaderKind::Holder(_)) if layer >= MOST_ENCLOSING => Err(too_deep()),
            Some(ReaderKind::Holder(holder)) => guarded(|| self.unfold(holder, &inner.holding(layer), input)),
            None => {
                self.tour.give(inner, bare(&inner.path, Body::Raw(bytes)));
                Ok(())
            }
        };
        if let Err(fault) = read {
            self.tour.enter(inner);
            self.tour.leave_out(inner, &fault);
        }
    }
}

fn too_large() -> ConvertFault {
    ConvertFault::Refused(TOO_LARGE_INSIDE.to_owned())
}

fn too_deep() -> ConvertFault {
    ConvertFault::Refused(TOO_DEEP.to_owned())
}

fn unheld(part: &str) -> ConvertFault {
    ConvertFault::Refused(format!("the office file names `{part}`, which it does not hold"))
}

fn is_of(path: &str, family: &str) -> bool {
    kind(path).is_some_and(|kind| kind.name == family)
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
    let mut entry = archive.alone(listed)?;
    if entry.size() > MOST_INSIDE {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    let read = entry.read_to_end(&mut bytes);
    read.map_err(|error| ConvertFault::Refused(format!("cannot be unpacked: {error}")))?;
    Ok(bytes)
}
