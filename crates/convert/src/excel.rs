pub(crate) mod reference;
mod rich;
mod calendar;
mod format;
mod shared;
mod styles;
mod workbook;
pub(crate) mod columns;
pub(crate) mod merges;
pub(crate) mod bundle;
mod cell;
mod sheet;

use std::collections::BTreeSet;

use sift_proto::block::Piece;

use self::cell::Book;
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::input::Input;
use crate::office::package::OfficeFile;

const WORKSHEET: &str = "worksheet";
const SHARED_STRINGS: &str = "sharedStrings";
const STYLES: &str = "styles";

pub(crate) fn parse(input: Input<'_>) -> Result<Vec<Piece>, ConvertFault> {
    let mut package = OfficeFile::open(input)?;
    let main = package.main()?;
    let workbook = workbook::read(&mut package, &main)?;
    let links = package.relations(&main)?;
    let strings = shared::read(&mut package, links.parts(SHARED_STRINGS).next())?;
    let styles = styles::read(&mut package, links.parts(STYLES).next())?;
    let book = Book { strings: &strings, styles: &styles, epoch: workbook.epoch };
    let mut blocks = Blocks::default();
    let mut read = BTreeSet::new();
    for tab in workbook.tabs.iter().filter(|tab| !tab.hidden) {
        let part = links.part(&tab.link).ok_or_else(|| {
            ConvertFault::Refused(format!(
                "the workbook names the sheet `{}` without a relationship to its part",
                tab.name
            ))
        })?;
        if links.kind(&tab.link) != Some(WORKSHEET) {
            continue;
        }
        if !read.insert(part) {
            return Err(ConvertFault::Refused(format!("the workbook names the part `{part}` twice, for two sheets")));
        }
        sheet::read(&mut package, part, &tab.name, &book, &mut blocks)?;
    }
    Ok(blocks.finish())
}
