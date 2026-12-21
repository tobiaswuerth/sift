mod refs;

use std::io::Read;

use self::refs::{parse_spot, positive};
use super::MOST_CELL_BYTES;
use super::date::Epoch;
use super::format;
use super::grid::{MergedRange, SheetData, Spot};
use super::styles::Styles;
use crate::fault::ConvertFault;
use crate::office::{Skip, flagged};
use crate::xml::{Event, Events, XmlElement};

const MOST_CELLS: usize = 1 << 16;
const MOST_MERGES: usize = 1 << 12;
const MOST_MERGED_ROWS: usize = 1 << 12;
const MOST_MERGED_COLUMNS: usize = 1 << 10;

#[derive(Clone, Copy)]
enum CellShape {
    Number,
    Shared,
    Inline,
    Text,
    Boolean,
    Error,
    Date,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpotKind {
    None,
    Value,
    Text,
}

struct CellDraft {
    spot: Spot,
    shape: CellShape,
    style: usize,
    value: String,
    inline: String,
}

struct SheetScan<'a> {
    data: SheetData,
    shared: &'a [String],
    styles: &'a Styles,
    epoch: Epoch,
    cells: usize,
    merges: usize,
    row: usize,
    column: usize,
    draft: Option<CellDraft>,
    spot: SpotKind,
    skip: Skip,
}

impl<'a> SheetScan<'a> {
    const fn new(shared: &'a [String], styles: &'a Styles, epoch: Epoch) -> Self {
        Self {
            data: SheetData::new(),
            shared,
            styles,
            epoch,
            cells: 0,
            merges: 0,
            row: 0,
            column: 0,
            draft: None,
            spot: SpotKind::None,
            skip: Skip::new(),
        }
    }
}

pub(crate) fn read<R: Read>(
    input: R,
    shared: &[String],
    styles: &Styles,
    epoch: Epoch,
) -> Result<SheetData, ConvertFault> {
    let mut events = Events::new(input);
    let mut scan = SheetScan::new(shared, styles, epoch);
    while let Some(event) = events.next()? {
        step(&mut scan, event)?;
    }
    Ok(scan.data)
}

fn step(scan: &mut SheetScan<'_>, event: Event) -> Result<(), ConvertFault> {
    match event {
        Event::Start(element) => open(scan, &element)?,
        Event::Empty(element) => empty(scan, &element)?,
        Event::End(name) => close(scan, &name)?,
        Event::Text(content) => keep_text(scan, &content),
    }
    Ok(())
}

fn keep_text(scan: &mut SheetScan<'_>, content: &str) {
    if scan.skip.active() {
        return;
    }
    if scan.spot == SpotKind::Value
        && let Some(draft) = scan.draft.as_mut()
    {
        draft.value.push_str(content);
    }
    if scan.spot == SpotKind::Text
        && let Some(draft) = scan.draft.as_mut()
    {
        draft.inline.push_str(content);
    }
}

fn open(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    if scan.skip.open()? {
        return Ok(());
    }
    match element.name() {
        "row" => begin_row(scan, element)?,
        "c" => begin_cell(scan, element)?,
        "v" => scan.spot = SpotKind::Value,
        "t" => scan.spot = SpotKind::Text,
        "rPh" => scan.skip.begin(),
        _ => leaf(scan, element)?,
    }
    Ok(())
}

fn empty(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    if scan.skip.active() {
        return Ok(());
    }
    match element.name() {
        "c" => {
            begin_cell(scan, element)?;
            finish_cell(scan)?;
        }
        "row" => begin_row(scan, element)?,
        _ => leaf(scan, element)?,
    }
    Ok(())
}

fn leaf(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "col" => column(scan, element),
        "mergeCell" => merge(scan, element),
        _ => Ok(()),
    }
}

fn close(scan: &mut SheetScan<'_>, name: &str) -> Result<(), ConvertFault> {
    if scan.skip.close() {
        return Ok(());
    }
    match name {
        "c" => finish_cell(scan)?,
        "v" if scan.spot == SpotKind::Value => scan.spot = SpotKind::None,
        "t" if scan.spot == SpotKind::Text => scan.spot = SpotKind::None,
        _ => {}
    }
    Ok(())
}

fn begin_row(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    let number = match element.attribute("r") {
        Some(text) => positive(text, "a row")?,
        None => scan.row.saturating_add(1).max(1),
    };
    scan.row = number;
    scan.column = 0;
    if flagged(element.attribute("hidden")) {
        scan.data.hide_row(number);
    }
    Ok(())
}

fn begin_cell(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    let shape = shape(element.attribute("t"));
    let style = element.attribute("s").map_or(0, |text| text.trim().parse::<usize>().unwrap_or(0));
    let spot = if let Some(text) = element.attribute("r") {
        parse_spot(text)?
    } else {
        scan.column = scan.column.saturating_add(1);
        let row = if scan.row == 0 { 1 } else { scan.row };
        Spot { row, column: scan.column }
    };
    scan.column = spot.column;
    scan.cells = scan.cells.checked_add(1).ok_or_else(too_many_cells)?;
    if scan.cells > MOST_CELLS {
        return Err(too_many_cells());
    }
    scan.draft = Some(CellDraft { spot, shape, style, value: String::new(), inline: String::new() });
    scan.spot = SpotKind::None;
    Ok(())
}

fn finish_cell(scan: &mut SheetScan<'_>) -> Result<(), ConvertFault> {
    let Some(draft) = scan.draft.take() else { return Ok(()) };
    let text = cell_text(&draft, scan.shared, scan.styles, scan.epoch)?;
    if let Some(text) = text {
        scan.data.add_cell(draft.spot, text);
    }
    scan.spot = SpotKind::None;
    Ok(())
}

fn shape(value: Option<&str>) -> CellShape {
    match value.unwrap_or("n") {
        "s" => CellShape::Shared,
        "inlineStr" => CellShape::Inline,
        "str" => CellShape::Text,
        "b" => CellShape::Boolean,
        "e" => CellShape::Error,
        "d" => CellShape::Date,
        _ => CellShape::Number,
    }
}

fn cell_text(
    draft: &CellDraft,
    shared: &[String],
    styles: &Styles,
    epoch: Epoch,
) -> Result<Option<String>, ConvertFault> {
    let text = match draft.shape {
        CellShape::Number => number_text(draft, styles, epoch)?,
        CellShape::Shared => shared_text(draft, shared)?,
        CellShape::Inline => draft.inline.clone(),
        CellShape::Text | CellShape::Error | CellShape::Date => draft.value.clone(),
        CellShape::Boolean => boolean_text(draft)?,
    };
    if text.len() > MOST_CELL_BYTES {
        return Err(cell_size());
    }
    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(text))
}

fn number_text(draft: &CellDraft, styles: &Styles, epoch: Epoch) -> Result<String, ConvertFault> {
    let text = draft.value.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let number = match text.parse::<f64>() {
        Ok(number) => number,
        Err(error) => {
            return Err(ConvertFault::Refused(format!(
                "a number cell holds `{text}`, which the converter cannot read: {error}"
            )));
        }
    };
    if !number.is_finite() {
        return Err(ConvertFault::Refused(format!("a number cell holds `{text}`, which the converter cannot read")));
    }
    Ok(format::shown(styles.code(draft.style), number, epoch))
}

fn shared_text(draft: &CellDraft, shared: &[String]) -> Result<String, ConvertFault> {
    let text = draft.value.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let index = match text.parse::<usize>() {
        Ok(index) => index,
        Err(error) => {
            return Err(ConvertFault::Refused(format!(
                "a cell names shared text `{text}`, which the converter cannot read: {error}"
            )));
        }
    };
    let Some(held) = shared.get(index) else {
        return Err(ConvertFault::Refused(format!(
            "a cell names shared text `{text}`, which the workbook does not hold"
        )));
    };
    Ok(held.clone())
}

fn boolean_text(draft: &CellDraft) -> Result<String, ConvertFault> {
    let lowered = draft.value.trim().to_ascii_lowercase();
    match lowered.as_str() {
        "1" | "true" => Ok("TRUE".to_owned()),
        "0" | "false" => Ok("FALSE".to_owned()),
        _ => Err(ConvertFault::Refused(format!(
            "a boolean cell holds `{}`, which the converter cannot read",
            draft.value.trim()
        ))),
    }
}

fn cell_size() -> ConvertFault {
    ConvertFault::Refused(format!("a cell holds more than {MOST_CELL_BYTES} bytes"))
}

fn too_many_cells() -> ConvertFault {
    ConvertFault::Refused(format!("a sheet holds more than {MOST_CELLS} cells"))
}

fn column(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    if !flagged(element.attribute("hidden")) {
        return Ok(());
    }
    let first = column_bound(element, "min")?;
    let last = column_bound(element, "max")?;
    if first > last {
        return Err(bad_column());
    }
    scan.data.hide_column(first, last);
    Ok(())
}

fn column_bound(element: &XmlElement, name: &str) -> Result<usize, ConvertFault> {
    let Some(text) = element.attribute(name) else {
        return Err(bad_column());
    };
    positive(text, "a column")
        .map_err(|error| ConvertFault::Refused(format!("a hidden column range cannot be read: {error}")))
}

fn bad_column() -> ConvertFault {
    ConvertFault::Refused("a hidden column range cannot be read".to_owned())
}

fn merge(scan: &mut SheetScan<'_>, element: &XmlElement) -> Result<(), ConvertFault> {
    let Some(reference) = element.attribute("ref").filter(|text| !text.trim().is_empty()) else {
        return Err(ConvertFault::Refused("a merged range has no reference".to_owned()));
    };
    let Some((first, last)) = reference.split_once(':') else {
        return Err(ConvertFault::Refused(format!("a merged range `{reference}` is not a range")));
    };
    let start = parse_spot(first)?;
    let end = parse_spot(last)?;
    let normalized = MergedRange {
        first: Spot { row: start.row.min(end.row), column: start.column.min(end.column) },
        last: Spot { row: start.row.max(end.row), column: start.column.max(end.column) },
    };
    let rows = normalized.last.row.saturating_sub(normalized.first.row).saturating_add(1);
    let columns = normalized.last.column.saturating_sub(normalized.first.column).saturating_add(1);
    if rows > MOST_MERGED_ROWS || columns > MOST_MERGED_COLUMNS {
        return Err(ConvertFault::Refused("a merged range is larger than the converter reads".to_owned()));
    }
    if scan.merges >= MOST_MERGES {
        return Err(ConvertFault::Refused(format!("a sheet holds more than {MOST_MERGES} merged ranges")));
    }
    scan.merges = scan.merges.saturating_add(1);
    scan.data.add_merge(normalized.first, normalized.last);
    Ok(())
}
