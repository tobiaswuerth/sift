use std::collections::BTreeMap;
use std::io::Read;

use super::format::Code;
use super::reference::number;
use crate::fault::ConvertFault;
use crate::office::package::OfficeFile;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_CUSTOM_FORMATS: usize = 1 << 10;
const MOST_CELL_FORMATS: usize = 1 << 16;
const MOST_FORMAT_BYTES: usize = 1 << 10;
const GENERAL: &str = "General";

const LOCAL_DATES: [u32; 11] = [27, 28, 29, 30, 31, 36, 50, 51, 54, 57, 58];
const LOCAL_TIMES: [u32; 6] = [34, 35, 52, 53, 55, 56];
const DATE: &str = "yyyy-mm-dd";
const TIME_BELOW_A_DAY: &str = "[<1]h:mm:ss;yyyy-mm-dd";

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
    Builtin { id: 12, code: "# ?/?" },
    Builtin { id: 13, code: "# ??/??" },
    Builtin { id: 14, code: DATE },
    Builtin { id: 15, code: "d-mmm-yy" },
    Builtin { id: 16, code: "d-mmm" },
    Builtin { id: 17, code: "mmm-yy" },
    Builtin { id: 18, code: "h:mm AM/PM" },
    Builtin { id: 19, code: "h:mm:ss AM/PM" },
    Builtin { id: 20, code: "h:mm" },
    Builtin { id: 21, code: "h:mm:ss" },
    Builtin { id: 22, code: "yyyy-mm-dd h:mm" },
    Builtin { id: 32, code: "h:mm" },
    Builtin { id: 33, code: "h:mm:ss" },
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

pub(super) struct Styles {
    codes: Vec<Code>,
    chosen: Vec<usize>,
}

impl Styles {
    pub(super) fn code(&self, style: usize) -> Option<&Code> {
        self.codes.get(*self.chosen.get(style)?)
    }
}

pub(super) fn read(package: &mut OfficeFile<'_>, part: Option<&str>) -> Result<Styles, ConvertFault> {
    let mut customs = BTreeMap::new();
    let mut ids = Vec::new();
    if let Some(part) = part {
        let mut events = package.part(part)?;
        events.root()?;
        while let Some(child) = events.child()? {
            if child.is(Namespace::Sheet, "numFmts") {
                read_customs(&mut events, &mut customs)?;
            } else if child.is(Namespace::Sheet, "cellXfs") {
                read_cell_formats(&mut events, &mut ids)?;
            } else {
                events.skip()?;
            }
        }
    }
    Ok(styles(&customs, &ids))
}

fn styles(customs: &BTreeMap<u32, String>, ids: &[u32]) -> Styles {
    let mut codes = Vec::new();
    let mut parsed: BTreeMap<u32, usize> = BTreeMap::new();
    let mut chosen = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(position) = parsed.get(id) {
            chosen.push(*position);
            continue;
        }
        let written = customs.get(id).map_or_else(|| builtin(*id), String::as_str);
        codes.push(Code::parse(written).unwrap_or_default());
        let position = codes.len().saturating_sub(1);
        parsed.insert(*id, position);
        chosen.push(position);
    }
    if chosen.is_empty() {
        codes.push(Code::default());
        chosen.push(0);
    }
    Styles { codes, chosen }
}

fn builtin(id: u32) -> &'static str {
    if LOCAL_DATES.contains(&id) {
        return DATE;
    }
    if LOCAL_TIMES.contains(&id) {
        return TIME_BELOW_A_DAY;
    }
    BUILTINS.iter().find(|builtin| builtin.id == id).map_or(GENERAL, |builtin| builtin.code)
}

fn read_customs<R: Read>(events: &mut Events<R>, customs: &mut BTreeMap<u32, String>) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "numFmt") {
            if customs.len() >= MOST_CUSTOM_FORMATS {
                return Err(ConvertFault::Refused(format!(
                    "the styles name more than {MOST_CUSTOM_FORMATS} number formats"
                )));
            }
            add_custom(&child, customs)?;
        }
        events.skip()?;
    }
    Ok(())
}

fn add_custom(element: &Tag, customs: &mut BTreeMap<u32, String>) -> Result<(), ConvertFault> {
    let written = element.attribute(Namespace::Unbound, "numFmtId");
    let written = written.ok_or_else(|| ConvertFault::Refused("a number format has no id".to_owned()))?;
    let id = number(written).ok_or_else(|| {
        ConvertFault::Refused(format!("a number format id `{written}` cannot be read: it is no number"))
    })?;
    let code = element.attribute(Namespace::Unbound, "formatCode");
    let code = code.ok_or_else(|| ConvertFault::Refused("a number format has no code".to_owned()))?;
    if code.len() > MOST_FORMAT_BYTES {
        return Err(ConvertFault::Refused(format!("a number format holds more than {MOST_FORMAT_BYTES} bytes")));
    }
    customs.insert(id, code.to_owned());
    Ok(())
}

fn read_cell_formats<R: Read>(events: &mut Events<R>, ids: &mut Vec<u32>) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "xf") {
            if ids.len() >= MOST_CELL_FORMATS {
                return Err(ConvertFault::Refused(format!(
                    "the styles name more than {MOST_CELL_FORMATS} cell formats"
                )));
            }
            let id = match child.attribute(Namespace::Unbound, "numFmtId") {
                Some(written) => number(written).ok_or_else(|| {
                    ConvertFault::Refused(format!("a cell format id `{written}` cannot be read: it is no number"))
                })?,
                None => 0,
            };
            ids.push(id);
        }
        events.skip()?;
    }
    Ok(())
}
