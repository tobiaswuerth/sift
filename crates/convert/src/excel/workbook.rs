use super::date::Epoch;
use crate::archive::Archive;
use crate::fault::ConvertFault;
use crate::office::flagged;
use crate::xml::{Event, Events, XmlElement};

const WORKBOOK: &str = "xl/workbook.xml";
const MOST_SHEETS: usize = 1 << 12;

pub(crate) struct SheetEntry {
    pub(crate) name: String,
    pub(crate) reference: String,
    pub(crate) hidden: bool,
}

pub(crate) struct Workbook {
    pub(crate) sheets: Vec<SheetEntry>,
    pub(crate) epoch: Epoch,
}

struct BookScan {
    sheets: Vec<SheetEntry>,
    epoch: Epoch,
}

impl BookScan {
    const fn new() -> Self {
        Self { sheets: Vec::new(), epoch: Epoch::From1900 }
    }
}

pub(crate) fn read(archive: &mut Archive<'_>) -> Result<Workbook, ConvertFault> {
    let Some(entry) = archive.entry(WORKBOOK)? else {
        return Err(ConvertFault::Refused("the Excel file does not hold xl/workbook.xml".to_owned()));
    };
    let mut events = Events::new(entry);
    let mut scan = BookScan::new();
    while let Some(event) = events.next()? {
        step(&mut scan, event)?;
    }
    Ok(Workbook { sheets: scan.sheets, epoch: scan.epoch })
}

fn step(scan: &mut BookScan, event: Event) -> Result<(), ConvertFault> {
    match event {
        Event::Start(element) | Event::Empty(element) => item(scan, &element),
        Event::End(_) | Event::Text(_) => Ok(()),
    }
}

fn item(scan: &mut BookScan, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "sheet" => sheet(scan, element),
        "workbookPr" => {
            if flagged(element.attribute("date1904")) {
                scan.epoch = Epoch::From1904;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn sheet(scan: &mut BookScan, element: &XmlElement) -> Result<(), ConvertFault> {
    let Some(name) = element.attribute("name") else {
        return Err(ConvertFault::Refused("the workbook names a sheet without a name".to_owned()));
    };
    if name.trim().is_empty() {
        return Err(ConvertFault::Refused("the workbook names a sheet without a name".to_owned()));
    }
    let Some(reference) = element.attribute("r:id").filter(|id| !id.is_empty()) else {
        return Err(ConvertFault::Refused("the workbook names a sheet without a reference".to_owned()));
    };
    if scan.sheets.len() >= MOST_SHEETS {
        return Err(ConvertFault::Refused(format!("the workbook holds more than {MOST_SHEETS} sheets")));
    }
    let hidden = element.attribute("state").is_some_and(|state| !state.trim().eq_ignore_ascii_case("visible"));
    scan.sheets.push(SheetEntry { name: name.to_owned(), reference: reference.to_owned(), hidden });
    Ok(())
}
