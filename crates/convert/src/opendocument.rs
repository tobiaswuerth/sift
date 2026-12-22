mod styles;
mod inline;
mod flow;
mod sheet;
mod deck;

use std::io::Read;

use sift_proto::block::Piece;

use self::flow::OpenFlow;
use self::styles::OpenStyles;
use crate::archive::Archive;
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::xml::{Events, Namespace};

const OPEN_CONTENT: &str = "content.xml";
const NO_OPEN_DOCUMENT: &str = "is not an OpenDocument file: it holds no content.xml";

pub(crate) fn parse(input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let mut archive = Archive::open(input)?;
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

fn read_body<R: Read>(events: &mut Events<R>, styles: &OpenStyles, blocks: &mut Blocks) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::OpenOffice, "text") {
            let mut found = |kind, text: &str| blocks.add(kind, text).map(drop);
            OpenFlow::new(styles, &mut found).read(events)?;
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
