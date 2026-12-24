mod lists;
mod styles;
mod held;
mod label;
mod inline;
mod flow;
mod furniture;
mod sheet;
mod deck;

use std::io::Read;

use sift_core::text::Kind;

use self::flow::OpenFlow;
use self::furniture::PageFurniture;
use self::held::HeldText;
use self::label::OpenSaid;
use self::styles::OpenStyles;
use crate::archive::Archive;
use crate::blocks::Blocks;
use crate::fault::{ConvertFault, LOCKED};
use crate::input::Input;
use crate::office::illustrations::{Illustrated, Illustrations};
use crate::office::xml::{Events, Namespace};

const OPEN_CONTENT: &str = "content.xml";
const OPEN_STYLES: &str = "styles.xml";
const OPEN_MANIFEST: &str = "META-INF/manifest.xml";
const OPEN_WRAPPED: &str = "encrypted-package";
const OPEN_ENTRY_PATH: &str = "full-path";
const OPEN_SEALED: &str = "encryption-data";
const FLAT_MARKS: [&[u8]; 2] = [b"<", b"\xEF\xBB\xBF<"];
const NO_FLAT_DOCUMENT: &str = "is not an OpenDocument file: its XML holds no office:document";
const STYLES_UNREAD: &str = "The styles of this file could not be read, so words that a style hides may be shown";
const NO_OPEN_DOCUMENT: &str = "is not an OpenDocument file: it holds no content.xml";

#[derive(Default)]
struct OpenReader {
    body: Blocks,
    furniture: PageFurniture,
    pictures: Illustrations,
    written: bool,
}

pub(crate) fn parse(mut input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
    for mark in FLAT_MARKS {
        if input.begins_with(mark)? {
            return flat(input);
        }
    }
    packed(input)
}

fn flat(input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
    let mut events = Events::new(input);
    if !events.root()?.is(Namespace::OpenOffice, "document") {
        return Err(ConvertFault::Refused(NO_FLAT_DOCUMENT.to_owned()));
    }
    let mut reader = OpenReader::default();
    reader.read(&mut events, OpenStyles::default())?;
    reader.finish(None)
}

fn packed(input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
    let mut archive = Archive::package(input)?;
    if matches!(locked(&mut archive), Ok(true)) {
        return Err(ConvertFault::Refused(LOCKED.to_owned()));
    }
    let (styles, damage) = match named_styles(&mut archive) {
        Ok(styles) => (styles, None),
        Err(fault) => (OpenStyles::default(), Some(fault)),
    };
    let content = archive.entry(OPEN_CONTENT)?.ok_or_else(|| ConvertFault::Refused(NO_OPEN_DOCUMENT.to_owned()))?;
    let mut events = Events::new(content);
    events.root()?;
    let mut reader = OpenReader::default();
    reader.read(&mut events, styles)?;
    drop(events);
    if reader.written {
        reader.furniture = furnished(&mut archive).or_else(|fault| PageFurniture::unread(&fault))?;
    }
    if let Some(fault) = damage {
        reader.body.add(Kind::Paragraph, &format!("{STYLES_UNREAD}: {fault}"))?;
    }
    reader.finish(Some(archive))
}

fn furnished(archive: &mut Archive<'_>) -> Result<PageFurniture, ConvertFault> {
    let mut reader = OpenReader::default();
    if let Some(styles) = archive.entry(OPEN_STYLES)? {
        let mut events = Events::new(styles);
        events.root()?;
        reader.read(&mut events, OpenStyles::default())?;
    }
    Ok(reader.furniture)
}

fn named_styles(archive: &mut Archive<'_>) -> Result<OpenStyles, ConvertFault> {
    let mut styles = OpenStyles::default();
    let Some(held) = archive.entry(OPEN_STYLES)? else { return Ok(styles) };
    let mut events = Events::new(held);
    events.root()?;
    while let Some(child) = events.child()? {
        if child.is(Namespace::OpenOffice, "styles") {
            styles.read_common(&mut events)?;
        } else {
            events.skip()?;
        }
    }
    Ok(styles)
}

impl OpenReader {
    fn read<R: Read>(&mut self, events: &mut Events<R>, mut styles: OpenStyles) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::OpenOffice, "styles") {
                styles.read_common(events)?;
            } else if child.is(Namespace::OpenOffice, "automatic-styles") {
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
                let mut found = |said: OpenSaid, text: &str| self.tell(said, text);
                OpenFlow::new(styles, &HeldText::default(), &mut found).read(events)?;
            } else if child.is(Namespace::OpenOffice, "spreadsheet") {
                sheet::read(events, styles, &mut self.body, &mut self.pictures)?;
            } else if child.is(Namespace::OpenOffice, "presentation") {
                deck::read(events, styles, &mut self.body, &mut self.pictures)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn tell(&mut self, said: OpenSaid, text: &str) -> Result<(), ConvertFault> {
        match said {
            OpenSaid::Words(kind) => self.body.add(kind, text).map(drop),
            OpenSaid::Picture => self.body.add(Kind::Paragraph, text).map(drop),
            OpenSaid::Shown => {
                self.pictures.show(text);
                Ok(())
            }
        }
    }

    fn finish(self, package: Option<Archive<'_>>) -> Result<Illustrated<'_>, ConvertFault> {
        let Self { body, furniture: PageFurniture { headers, footers }, pictures, written } = self;
        let told = if written { headers.told.followed_by(body)?.followed_by(footers.told)? } else { body };
        Ok(Illustrated { blocks: told.finish(), pictures, package })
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
