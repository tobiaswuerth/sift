mod styles;
mod held;
mod inline;
mod flow;
mod sheet;
mod deck;

use std::io::Read;

use sift_proto::block::Piece;

use self::flow::OpenFlow;
use self::held::HeldText;
use self::styles::OpenStyles;
use crate::archive::Archive;
use crate::blocks::Blocks;
use crate::fault::{ConvertFault, LOCKED};
use crate::input::Input;
use crate::office::xml::{Events, Namespace};

const OPEN_CONTENT: &str = "content.xml";
const OPEN_MANIFEST: &str = "META-INF/manifest.xml";
const OPEN_WRAPPED: &str = "encrypted-package";
const OPEN_ENTRY_PATH: &str = "full-path";
const OPEN_SEALED: &str = "encryption-data";
const NO_OPEN_DOCUMENT: &str = "is not an OpenDocument file: it holds no content.xml";

pub(crate) fn parse(input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let mut archive = Archive::open(input)?;
    if matches!(locked(&mut archive), Ok(true)) {
        return Err(ConvertFault::Refused(LOCKED.to_owned()));
    }
    let content = archive.entry(OPEN_CONTENT)?.ok_or_else(|| ConvertFault::Refused(NO_OPEN_DOCUMENT.to_owned()))?;
    let mut events = Events::new(content);
    events.root()?;
    let mut styles = OpenStyles::default();
    let mut blocks = Blocks::default();
    while let Some(child) = events.child()? {
        if child.is(Namespace::OpenOffice, "automatic-styles") {
            styles.read(&mut events)?;
        } else if child.is(Namespace::OpenOffice, "body") {
            read_body(&mut events, &styles, &mut blocks)?;
        } else {
            events.skip()?;
        }
    }
    Ok(blocks.finish())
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

fn read_body<R: Read>(events: &mut Events<R>, styles: &OpenStyles, blocks: &mut Blocks) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::OpenOffice, "text") {
            let mut found = |kind, text: &str| blocks.add(kind, text).map(drop);
            OpenFlow::new(styles, &HeldText::default(), &mut found).read(events)?;
        } else if child.is(Namespace::OpenOffice, "spreadsheet") {
            sheet::read(events, styles, blocks)?;
        } else if child.is(Namespace::OpenOffice, "presentation") {
            deck::read(events, styles, blocks)?;
        } else {
            events.skip()?;
        }
    }
    Ok(())
}
