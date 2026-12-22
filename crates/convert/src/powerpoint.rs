mod text;
mod shapes;

use std::collections::BTreeSet;

use sift_proto::block::Piece;

use self::shapes::{Page, read_shapes};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::package::OfficeFile;
use crate::office::xml::Namespace;
use crate::slide::Voice;

const SLIDE_NOTES: &str = "notesSlide";
const MOST_SLIDES: usize = 1 << 12;

pub(crate) fn parse(input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let mut package = OfficeFile::open(input)?;
    let main = package.main()?;
    let listed = slide_ids(&mut package, &main)?;
    let slides = package.relations(&main)?;
    let mut blocks = Blocks::default();
    let mut read = BTreeSet::new();
    for (number, id) in (1_u32..).zip(&listed) {
        let unheld = || ConvertFault::Refused(format!("the deck lists the slide `{id}`, which the file does not hold"));
        let slide = slides.part(id).ok_or_else(unheld)?;
        let shown =
            read_part(&mut package, slide, &mut read, Page { blocks: &mut blocks, number, voice: Voice::Slide })?;
        let notes = package.relations(slide)?.parts(SLIDE_NOTES).next().map(str::to_owned);
        if let Some(notes) = notes.filter(|_| shown) {
            read_part(&mut package, &notes, &mut read, Page { blocks: &mut blocks, number, voice: Voice::Notes })?;
        }
    }
    Ok(blocks.finish())
}

fn slide_ids(package: &mut OfficeFile<'_>, main: &str) -> Result<Vec<String>, ConvertFault> {
    let mut events = package.part(main)?;
    events.root()?;
    let mut ids = Vec::new();
    while let Some(child) = events.child()? {
        if !child.is(Namespace::Deck, "sldIdLst") {
            events.skip()?;
            continue;
        }
        while let Some(listed) = events.child()? {
            let unnamed = || ConvertFault::Refused("the deck lists a slide without a reference".to_owned());
            let id = listed.attribute(Namespace::Link, "id").filter(|id| !id.is_empty()).ok_or_else(unnamed)?;
            if ids.len() >= MOST_SLIDES {
                return Err(ConvertFault::Refused(format!("the deck holds more than {MOST_SLIDES} slides")));
            }
            ids.push(id.to_owned());
            events.skip()?;
        }
    }
    Ok(ids)
}

fn read_part(
    package: &mut OfficeFile<'_>,
    path: &str,
    read: &mut BTreeSet<String>,
    mut page: Page<'_>,
) -> Result<bool, ConvertFault> {
    if !read.insert(path.to_owned()) {
        return Err(ConvertFault::Refused(format!("the deck uses the part `{path}` twice")));
    }
    let mut events = package.part(path)?;
    let shown = events.root()?.on(Namespace::Unbound, "show");
    if shown {
        read_shapes(&mut events, &mut page)?;
    }
    Ok(shown)
}
