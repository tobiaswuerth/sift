mod styles;
mod held;
mod label;
mod inline;
mod flow;
mod furniture;
mod sheet;
mod deck;

use std::io::Read;

use sift_proto::block::Piece;

use self::flow::OpenFlow;
use self::furniture::PageFurniture;
use self::held::HeldText;
use self::inline::OpenSaid;
use self::styles::OpenStyles;
use crate::archive::Archive;
use crate::blocks::Blocks;
use crate::fault::{ConvertFault, LOCKED};
use crate::input::Input;
use crate::office::xml::{Events, Namespace};

const OPEN_CONTENT: &str = "content.xml";
const OPEN_STYLES: &str = "styles.xml";
const OPEN_MANIFEST: &str = "META-INF/manifest.xml";
const OPEN_WRAPPED: &str = "encrypted-package";
const OPEN_ENTRY_PATH: &str = "full-path";
const OPEN_SEALED: &str = "encryption-data";
const FLAT_MARKS: [&[u8]; 2] = [b"<", b"\xEF\xBB\xBF<"];
const NO_FLAT_DOCUMENT: &str = "is not an OpenDocument file: its XML holds no office:document";
const NO_OPEN_DOCUMENT: &str = "is not an OpenDocument file: it holds no content.xml";

#[derive(Default)]
struct OpenReader {
    body: Blocks,
    furniture: PageFurniture,
    written: bool,
}

pub(crate) fn parse(mut input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    for mark in FLAT_MARKS {
        if input.begins_with(mark)? {
            return flat(input);
        }
    }
    packed(input)
}

fn flat(input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let mut events = Events::new(input);
    if !events.root()?.is(Namespace::OpenOffice, "document") {
        return Err(ConvertFault::Refused(NO_FLAT_DOCUMENT.to_owned()));
    }
    let mut reader = OpenReader::default();
    reader.read(&mut events)?;
    reader.finish()
}

fn packed(input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let mut archive = Archive::open(input)?;
    if matches!(locked(&mut archive), Ok(true)) {
        return Err(ConvertFault::Refused(LOCKED.to_owned()));
    }
    let content = archive.entry(OPEN_CONTENT)?.ok_or_else(|| ConvertFault::Refused(NO_OPEN_DOCUMENT.to_owned()))?;
    let mut events = Events::new(content);
    events.root()?;
    let mut reader = OpenReader::default();
    reader.read(&mut events)?;
    drop(events);
    if reader.written {
        reader.furniture = furnished(&mut archive).or_else(|fault| PageFurniture::unread(&fault))?;
    }
    reader.finish()
}

fn furnished(archive: &mut Archive<'_>) -> Result<PageFurniture, ConvertFault> {
    let mut reader = OpenReader::default();
    if let Some(styles) = archive.entry(OPEN_STYLES)? {
        let mut events = Events::new(styles);
        events.root()?;
        reader.read(&mut events)?;
    }
    Ok(reader.furniture)
}

impl OpenReader {
    fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        let mut styles = OpenStyles::default();
        while let Some(child) = events.child()? {
            if child.is(Namespace::OpenOffice, "automatic-styles") {
                styles.read(events)?;
            } else if child.is(Namespace::OpenOffice, "master-styles") {
                self.read_furniture(events, &styles)?;
            } else if child.is(Namespace::OpenOffice, "body") {
                self.read_body(events, &styles)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn read_furniture<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        if let Some(fault) = events.tolerate(|events| self.furniture.read(events, styles))? {
            self.furniture = PageFurniture::unread(&fault)?;
        }
        Ok(())
    }

    fn read_body<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::OpenOffice, "text") {
                self.written = true;
                let mut found = |said: OpenSaid, text: &str| self.body.add(said.kind(), text).map(drop);
                OpenFlow::new(styles, &HeldText::default(), &mut found).read(events)?;
            } else if child.is(Namespace::OpenOffice, "spreadsheet") {
                sheet::read(events, styles, &mut self.body)?;
            } else if child.is(Namespace::OpenOffice, "presentation") {
                deck::read(events, styles, &mut self.body)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<Vec<Piece>, ConvertFault> {
        if !self.written {
            return Ok(self.body.finish());
        }
        let PageFurniture { headers, footers } = self.furniture;
        Ok(headers.told.followed_by(self.body)?.followed_by(footers.told)?.finish())
    }
}

fn locked(archive: &mut Archive<'_>) -> Result<bool, ConvertFault> {
    let Some(manifest) = archive.entry(OPEN_MANIFEST)? else { return Ok(false) };
    let mut listed = Events::of_any_type(manifest);
    listed.root()?;
    while let Some(entry) = listed.child()? {
        let path = entry.attribute(Namespace::Other, OPEN_ENTRY_PATH);
        let needed = path.is_some_and(|path| [OPEN_CONTENT, OPEN_WRAPPED].contains(&path));
        if sealed(&mut listed)? && needed {
            return Ok(true);
        }
    }
    Ok(false)
}

fn sealed<R: Read>(entry: &mut Events<R>) -> Result<bool, ConvertFault> {
    let mut found = false;
    while let Some(child) = entry.child()? {
        found |= child.name() == OPEN_SEALED;
        entry.skip()?;
    }
    Ok(found)
}
