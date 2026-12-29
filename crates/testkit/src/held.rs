use std::collections::BTreeMap;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::page::{PageToRead, ReadingCause};
use sift_core::time::Deadline;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::hold_layer::HoldLayerWriter;
use sift_store::holds::{DrawnAs, DrawnBy, HeldDocument, HeldPages, HeldPath, ListedPage, NewHold, PagesDrawn};
use sift_store::layer_writing::LayerWriting;
use sift_store::manifest::{Conversion, Layered, held_name};
use sift_store::publish::{drafted, promote};
use sift_store::records::{PageKey, ReadBy};
use sift_store::spool::Spool;

use crate::converter::DRAWN_AT_FIRST;

pub const HELD_AT: Stamp = Stamp { size: 9, changed: 4 };

#[must_use]
pub fn held_path(path: &str, content: ContentHash) -> HeldPath {
    HeldPath { path: path.to_owned(), stamp: HELD_AT, content, unfolds: None }
}

#[must_use]
pub const fn listed_page(page: u32, hash: ContentHash) -> ListedPage {
    ListedPage { page: PageToRead::whole(page, ReadingCause::Unseen), drawn: Some(DrawnAs::Picture { hash }) }
}

#[must_use]
pub fn hold(content: ContentHash, pictures: &[ContentHash]) -> NewHold {
    let converter = Conversion { name: "pdf".to_owned(), version: 3 };
    let listed = (1..).zip(pictures).map(|(page, picture)| listed_page(page, *picture)).collect();
    let text = format!("the blocks of {content}").into_bytes();
    NewHold { document: HeldDocument { content, converter }, pages: drawn_pages(listed), converted: text }
}

#[must_use]
pub fn drawn_pages(listed: Vec<ListedPage>) -> HeldPages {
    let by = ReadBy { readers: ContentHash::of(b"readers"), longest: 1540 };
    HeldPages { drawn: Some(DrawnBy { drawing: DRAWN_AT_FIRST, by }), listed }
}

#[must_use]
pub fn to_draw(hold: NewHold) -> NewHold {
    let pages = hold.pages.listed.into_iter().map(|listed| listed.page).collect();
    NewHold { pages: HeldPages::to_draw(pages), ..hold }
}

#[must_use]
pub fn pages_drawn(hold: &NewHold) -> Option<PagesDrawn> {
    let content = hold.document.content;
    let known = hold.pages.listed.iter().filter(|listed| listed.drawn.is_some());
    let listed: BTreeMap<PageKey, ListedPage> =
        known.map(|listed| (PageKey::of(content, &listed.page.view), listed.clone())).collect();
    let pages = wide(hold.pages.listed.len());
    let all = wide(listed.len()) == pages;
    Some(PagesDrawn { document: hold.document.clone(), drawn: hold.pages.drawn?, pages, all, listed })
}

pub fn put_holds(
    files: &dyn Files,
    folder: &Path,
    id: u64,
    deadline: Deadline,
    enter: impl FnOnce(&mut HoldLayerWriter<'_>) -> Result<(), Failure>,
) -> Result<Layered, Failure> {
    let name = held_name(id);
    let spools = HoldLayerWriter::SPOOLS.map(|tag| Spool::new(files, drafted(folder, &format!("{name}.{tag}"))));
    let mut writer = HoldLayerWriter::begin(files.create(&drafted(folder, &name))?, spools, deadline)?;
    enter(&mut writer)?;
    let imprint = writer.finish()?;
    promote(files, folder, &name)?;
    Ok(Layered { id, imprint })
}
