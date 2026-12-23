use std::io::Read;

use super::calendar::Epoch;
use crate::fault::ConvertFault;
use crate::grid::naming::sheet_name;
use crate::office::package::OfficeFile;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_SHEETS: usize = 1 << 12;
const HIDDEN_STATES: [&str; 2] = ["hidden", "veryHidden"];

pub(super) struct Tab {
    pub(super) name: String,
    pub(super) link: String,
    pub(super) hidden: bool,
}

pub(super) struct Workbook {
    pub(super) tabs: Vec<Tab>,
    pub(super) epoch: Epoch,
}

pub(super) fn read(package: &mut OfficeFile<'_>, main: &str) -> Result<Workbook, ConvertFault> {
    let mut events = package.part(main)?;
    if !events.root()?.is(Namespace::Sheet, "workbook") {
        return Err(ConvertFault::Refused(format!("the file's main part `{main}` is not an Excel workbook")));
    }
    let mut book = Workbook { tabs: Vec::new(), epoch: Epoch::From1900 };
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "workbookPr") && child.flagged(Namespace::Unbound, "date1904") {
            book.epoch = Epoch::From1904;
        }
        if child.is(Namespace::Sheet, "sheets") {
            read_tabs(&mut events, &mut book.tabs)?;
        } else {
            events.skip()?;
        }
    }
    Ok(book)
}

fn read_tabs<R: Read>(events: &mut Events<R>, tabs: &mut Vec<Tab>) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "sheet") {
            if tabs.len() >= MOST_SHEETS {
                return Err(ConvertFault::Refused(format!("the workbook holds more than {MOST_SHEETS} sheets")));
            }
            tabs.push(tab(&child)?);
        }
        events.skip()?;
    }
    Ok(())
}

fn tab(element: &Tag) -> Result<Tab, ConvertFault> {
    let name = element.attribute(Namespace::Unbound, "name").filter(|name| !name.trim().is_empty());
    let name = name.ok_or_else(|| ConvertFault::Refused("the workbook names a sheet without a name".to_owned()))?;
    let link = element.attribute(Namespace::Link, "id").filter(|link| !link.is_empty()).ok_or_else(|| {
        let name = sheet_name(name);
        ConvertFault::Refused(format!("the workbook names the sheet `{name}` without a reference to its part"))
    })?;
    let hidden =
        element.attribute(Namespace::Unbound, "state").is_some_and(|state| HIDDEN_STATES.contains(&state.trim()));
    Ok(Tab { name: sheet_name(name), link: link.to_owned(), hidden })
}
