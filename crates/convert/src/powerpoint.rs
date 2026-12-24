mod numbers;
mod bullets;
mod layouts;
mod text;
mod shapes;

use std::collections::BTreeSet;
use std::rc::Rc;

use sift_core::place::Place;
use sift_core::text::Kind;

use self::layouts::{SlideLayout, SlideLayouts};
use self::shapes::{Page, read_shapes};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::illustrations::{Illustrated, Illustrations};
use crate::office::package::OfficeFile;
use crate::office::xml::Namespace;
use crate::slide::Voice;

const SLIDE_NOTES: &str = "notesSlide";
const BULLETS_UNREAD: &str = "The bullets that slides take from their layout could not be read";
const MOST_SLIDES: usize = 1 << 12;

pub(crate) fn parse(input: Input<'_>) -> Result<Illustrated<'_>, ConvertFault> {
    let mut package = OfficeFile::open(input)?;
    let main = package.main()?;
    let listed = slide_ids(&mut package, &main)?;
    let slides = package.relations(&main)?;
    let mut blocks = Blocks::default();
    let mut pictures = Illustrations::default();
    let mut read = BTreeSet::new();
    let (mut layouts, bare) = (SlideLayouts::default(), SlideLayout::default());
    for (number, id) in (1_u32..).zip(&listed) {
        let unheld = || ConvertFault::Refused(format!("the deck lists the slide `{id}`, which the file does not hold"));
        let slide = slides.part(id)?.ok_or_else(unheld)?;
        let relations = package.relations(slide)?;
        let layout = match layouts.of_slide(&mut package, &relations) {
            Ok(layout) => layout,
            Err(fault) => {
                blocks.push(Kind::Paragraph, &format!("{BULLETS_UNREAD}: {fault}"), Place::Slide(number))?;
                Rc::default()
            }
        };
        let mut page = Page {
            blocks: &mut blocks,
            pictures: &mut pictures,
            relations: &relations,
            layout: &layout,
            number,
            voice: Voice::Slide,
        };
        let shown = read_part(&mut package, slide, &mut read, &mut page)?;
        if let Some(notes) = relations.first(SLIDE_NOTES)?.filter(|_| shown) {
            (page.voice, page.layout) = (Voice::Notes, &bare);
            read_part(&mut package, notes, &mut read, &mut page)?;
        }
    }
    Ok(Illustrated { blocks: blocks.finish(), pictures, package: Some(package.closed()) })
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
    page: &mut Page<'_>,
) -> Result<bool, ConvertFault> {
    if !read.insert(path.to_owned()) {
        return Err(ConvertFault::Refused(format!("the deck uses the part `{path}` twice")));
    }
    let mut events = package.part(path)?;
    let shown = events.root()?.on(Namespace::Unbound, "show");
    if shown {
        read_shapes(&mut events, page)?;
    }
    Ok(shown)
}
