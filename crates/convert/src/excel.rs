mod code;
mod date;
mod format;
mod styles;
mod shared;
mod workbook;
mod grid;
mod sheet;

use std::collections::BTreeSet;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::archive::{Archive, resolve};
use crate::fault::ConvertFault;
use crate::links::relationships;
use crate::office::push;
use crate::table::{Cell, Table};

pub(crate) const MOST_CELL_BYTES: usize = 64 << 10;
const WORKBOOK_RELS: &str = "xl/_rels/workbook.xml.rels";
const WORKSHEET_SUFFIX: &str = "/worksheet";
const CUT_ROWS: usize = 64;
const MOST_TABLE_CHARS: usize = 64 << 10;

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let mut archive = Archive::open(bytes)?;
    let book = workbook::read(&mut archive)?;
    let shared = shared::read(&mut archive)?;
    let styles = styles::read(&mut archive)?;
    let rels = relationships(&mut archive, WORKBOOK_RELS, WORKSHEET_SUFFIX)?;
    let mut seen = BTreeSet::new();
    let mut pieces = Vec::new();
    for entry in &book.sheets {
        if entry.hidden {
            continue;
        }
        let Some(target) = rels.get(&entry.reference) else {
            return Err(ConvertFault::Refused(format!(
                "the workbook names sheet `{}` without a relationship",
                entry.name
            )));
        };
        let path = resolve("xl", target)?;
        if !seen.insert(path.clone()) {
            return Err(ConvertFault::Refused(format!("the workbook references `{path}` twice")));
        }
        let Some(part) = archive.entry(&path)? else {
            return Err(ConvertFault::Refused(format!("the workbook names `{path}`, which the file does not hold")));
        };
        let rows = sheet::read(part, &shared, &styles, book.epoch)?.build()?;
        emit(&mut pieces, &entry.name, &rows)?;
    }
    Ok(pieces)
}

fn emit(pieces: &mut Vec<Piece>, name: &str, rows: &[Vec<Cell>]) -> Result<(), ConvertFault> {
    let Some(header) = rows.first() else { return Ok(()) };
    let mut next = 1_usize;
    loop {
        let mut cost = row_cost(header);
        let mut used = 0_usize;
        let mut end = next;
        while let Some(row) = rows.get(end) {
            let row_chars = row_cost(row);
            let too_many = used >= CUT_ROWS;
            let too_long = used > 0 && cost.saturating_add(row_chars) > MOST_TABLE_CHARS;
            if too_many || too_long {
                break;
            }
            cost = cost.saturating_add(row_chars);
            used = used.saturating_add(1);
            end = end.saturating_add(1);
        }
        let mut table = Table::new();
        table.push(copy_row(header))?;
        for row in rows.iter().skip(next).take(end.saturating_sub(next)) {
            table.push(copy_row(row))?;
        }
        let body = table.sealed().rendered();
        push(pieces, Kind::Table, &body, Place::Sheet(name.to_owned()))?;
        if end >= rows.len() {
            break;
        }
        next = end;
    }
    Ok(())
}

fn row_cost(row: &[Cell]) -> usize {
    let mut total = 0_usize;
    for cell in row {
        total = total.saturating_add(cell.text.len());
    }
    total
}

fn copy_row(row: &[Cell]) -> Vec<Cell> {
    row.iter()
        .map(|cell| Cell { text: cell.text.clone(), span: cell.span, tall: cell.tall, vertical: cell.vertical })
        .collect()
}
