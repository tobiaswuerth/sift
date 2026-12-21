use super::MOST_CELL_BYTES;
use crate::archive::Archive;
use crate::fault::ConvertFault;
use crate::office::Skip;
use crate::xml::{Event, Events, XmlElement};

const SHARED_STRINGS: &str = "xl/sharedStrings.xml";
const MOST_SHARED_STRINGS: usize = 1 << 16;

struct SharedScan {
    strings: Vec<String>,
    current: Option<String>,
    spot: bool,
    skip: Skip,
}

impl SharedScan {
    const fn new() -> Self {
        Self { strings: Vec::new(), current: None, spot: false, skip: Skip::new() }
    }
}

pub(crate) fn read(archive: &mut Archive<'_>) -> Result<Vec<String>, ConvertFault> {
    let Some(entry) = archive.entry(SHARED_STRINGS)? else {
        return Ok(Vec::new());
    };
    let mut events = Events::new(entry);
    let mut scan = SharedScan::new();
    while let Some(event) = events.next()? {
        step(&mut scan, event)?;
    }
    Ok(scan.strings)
}

fn step(scan: &mut SharedScan, event: Event) -> Result<(), ConvertFault> {
    match event {
        Event::Start(element) => open(scan, &element)?,
        Event::Empty(element) => empty(scan, &element)?,
        Event::End(name) => close(scan, &name)?,
        Event::Text(text) => {
            if let Some(current) = scan.current.as_mut()
                && scan.spot
                && !scan.skip.active()
            {
                current.push_str(&text);
            }
        }
    }
    Ok(())
}

fn open(scan: &mut SharedScan, element: &XmlElement) -> Result<(), ConvertFault> {
    if scan.skip.open()? {
        return Ok(());
    }
    match element.name() {
        "si" => scan.current = Some(String::new()),
        "rPh" => scan.skip.begin(),
        "t" => scan.spot = true,
        _ => {}
    }
    Ok(())
}

fn empty(scan: &mut SharedScan, element: &XmlElement) -> Result<(), ConvertFault> {
    if scan.skip.active() {
        return Ok(());
    }
    if element.name() == "si" {
        push(scan, String::new())?;
    }
    Ok(())
}

fn close(scan: &mut SharedScan, name: &str) -> Result<(), ConvertFault> {
    if scan.skip.close() {
        return Ok(());
    }
    match name {
        "si" => {
            let text = scan.current.take().unwrap_or_default();
            push(scan, text)?;
        }
        "t" => scan.spot = false,
        _ => {}
    }
    Ok(())
}

fn push(scan: &mut SharedScan, text: String) -> Result<(), ConvertFault> {
    if scan.strings.len() >= MOST_SHARED_STRINGS {
        return Err(ConvertFault::Refused(format!(
            "the workbook holds more than {MOST_SHARED_STRINGS} shared strings"
        )));
    }
    if text.len() > MOST_CELL_BYTES {
        return Err(ConvertFault::Refused(format!("a shared string holds more than {MOST_CELL_BYTES} bytes")));
    }
    scan.strings.push(text);
    Ok(())
}
