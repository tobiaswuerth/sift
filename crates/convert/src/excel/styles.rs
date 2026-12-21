use std::collections::BTreeMap;

use crate::archive::Archive;
use crate::fault::ConvertFault;
use crate::xml::{Event, Events, XmlElement};

const STYLES: &str = "xl/styles.xml";
const MOST_CUSTOM_FORMATS: usize = 1 << 10;
const MOST_CELL_FORMATS: usize = 1 << 12;
const MOST_FORMAT_CHARS: usize = 1 << 10;
const GENERAL: &str = "General";

struct Builtin {
    id: u32,
    code: &'static str,
}

const BUILTINS: &[Builtin] = &[
    Builtin { id: 0, code: "General" },
    Builtin { id: 1, code: "0" },
    Builtin { id: 2, code: "0.00" },
    Builtin { id: 3, code: "#,##0" },
    Builtin { id: 4, code: "#,##0.00" },
    Builtin { id: 5, code: "\"$\"#,##0_);(\"$\"#,##0)" },
    Builtin { id: 6, code: "\"$\"#,##0_);[Red](\"$\"#,##0)" },
    Builtin { id: 7, code: "\"$\"#,##0.00_);(\"$\"#,##0.00)" },
    Builtin { id: 8, code: "\"$\"#,##0.00_);[Red](\"$\"#,##0.00)" },
    Builtin { id: 9, code: "0%" },
    Builtin { id: 10, code: "0.00%" },
    Builtin { id: 11, code: "0.00E+00" },
    Builtin { id: 14, code: "mm-dd-yy" },
    Builtin { id: 15, code: "d-mmm-yy" },
    Builtin { id: 16, code: "d-mmm" },
    Builtin { id: 17, code: "mmm-yy" },
    Builtin { id: 18, code: "h:mm AM/PM" },
    Builtin { id: 19, code: "h:mm:ss AM/PM" },
    Builtin { id: 20, code: "h:mm" },
    Builtin { id: 21, code: "h:mm:ss" },
    Builtin { id: 22, code: "m/d/yy h:mm" },
    Builtin { id: 37, code: "#,##0 ;(#,##0)" },
    Builtin { id: 38, code: "#,##0 ;[Red](#,##0)" },
    Builtin { id: 39, code: "#,##0.00;(#,##0.00)" },
    Builtin { id: 40, code: "#,##0.00;[Red](#,##0.00)" },
    Builtin { id: 41, code: "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)" },
    Builtin { id: 42, code: "_(\"$\"* #,##0_);_(\"$\"* (#,##0);_(\"$\"* \"-\"_);_(@_)" },
    Builtin { id: 43, code: "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)" },
    Builtin { id: 44, code: "_(\"$\"* #,##0.00_);_(\"$\"* (#,##0.00);_(\"$\"* \"-\"??_);_(@_)" },
    Builtin { id: 45, code: "mm:ss" },
    Builtin { id: 46, code: "[h]:mm:ss" },
    Builtin { id: 47, code: "mmss.0" },
    Builtin { id: 48, code: "##0.0E+0" },
    Builtin { id: 49, code: "@" },
];

struct StyleScan {
    customs: BTreeMap<u32, String>,
    formats: Vec<String>,
    in_cells: bool,
}

impl StyleScan {
    const fn new() -> Self {
        Self { customs: BTreeMap::new(), formats: Vec::new(), in_cells: false }
    }
}

pub(crate) struct Styles {
    formats: Vec<String>,
}

impl Styles {
    const fn new() -> Self {
        Self { formats: Vec::new() }
    }

    pub(crate) fn code(&self, index: usize) -> &str {
        self.formats.get(index).map_or(GENERAL, String::as_str)
    }
}

fn builtin(id: u32) -> Option<&'static str> {
    BUILTINS.iter().find(|entry| entry.id == id).map(|entry| entry.code)
}

pub(crate) fn read(archive: &mut Archive<'_>) -> Result<Styles, ConvertFault> {
    let Some(entry) = archive.entry(STYLES)? else {
        return Ok(Styles::new());
    };
    let mut events = Events::new(entry);
    let mut scan = StyleScan::new();
    while let Some(event) = events.next()? {
        step(&mut scan, event)?;
    }
    Ok(Styles { formats: scan.formats })
}

fn step(scan: &mut StyleScan, event: Event) -> Result<(), ConvertFault> {
    match event {
        Event::Start(element) => open(scan, &element)?,
        Event::Empty(element) => leaf(scan, &element)?,
        Event::End(name) => {
            if name == "cellXfs" {
                scan.in_cells = false;
            }
        }
        Event::Text(_) => {}
    }
    Ok(())
}

fn open(scan: &mut StyleScan, element: &XmlElement) -> Result<(), ConvertFault> {
    if element.name() == "cellXfs" {
        scan.in_cells = true;
        return Ok(());
    }
    leaf(scan, element)
}

fn leaf(scan: &mut StyleScan, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "numFmt" => custom_format(scan, element),
        "xf" if scan.in_cells => cell_format(scan, element),
        _ => Ok(()),
    }
}

fn custom_format(scan: &mut StyleScan, element: &XmlElement) -> Result<(), ConvertFault> {
    let Some(id_text) = element.attribute("numFmtId") else {
        return Err(ConvertFault::Refused("a number format has no id".to_owned()));
    };
    let id = match id_text.trim().parse::<u32>() {
        Ok(value) => value,
        Err(error) => {
            return Err(ConvertFault::Refused(format!("a number format id `{id_text}` cannot be read: {error}")));
        }
    };
    let Some(code) = element.attribute("formatCode") else {
        return Err(ConvertFault::Refused("a number format has no code".to_owned()));
    };
    if code.len() > MOST_FORMAT_CHARS {
        return Err(ConvertFault::Refused(format!("a number format holds more than {MOST_FORMAT_CHARS} bytes")));
    }
    if scan.customs.len() >= MOST_CUSTOM_FORMATS {
        return Err(ConvertFault::Refused(format!("the styles name more than {MOST_CUSTOM_FORMATS} number formats")));
    }
    scan.customs.insert(id, code.to_owned());
    Ok(())
}

fn cell_format(scan: &mut StyleScan, element: &XmlElement) -> Result<(), ConvertFault> {
    let id = match element.attribute("numFmtId") {
        Some(text) => match text.trim().parse::<u32>() {
            Ok(value) => value,
            Err(error) => {
                return Err(ConvertFault::Refused(format!("a cell format id `{text}` cannot be read: {error}")));
            }
        },
        None => 0,
    };
    if scan.formats.len() >= MOST_CELL_FORMATS {
        return Err(ConvertFault::Refused(format!("the styles name more than {MOST_CELL_FORMATS} cell formats")));
    }
    let code = scan
        .customs
        .get(&id)
        .map_or_else(|| builtin(id).map_or_else(|| GENERAL.to_owned(), str::to_owned), Clone::clone);
    scan.formats.push(code);
    Ok(())
}
