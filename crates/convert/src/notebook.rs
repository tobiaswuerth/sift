mod texts;
mod outputs;

use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, SeqAccess, Visitor};
use sift_core::markup::markdown;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use self::outputs::NotebookOutputs;
use self::texts::{AttachedNames, NotebookObject, NotebookSource, meant, said};
use crate::blocks::{MOST_PIECES, MOST_TEXT, TOO_MANY_PIECES, TOO_MUCH_TEXT, fitted};
use crate::fault::ConvertFault;
use crate::layout::pieces;

const NO_NOTEBOOK: &str = "is not a notebook that can be read";
const WRITTEN: &str = "markdown";
const PROGRAM: &str = "code";
const UNFORMATTED: &str = "raw";
const TITLE: &str = "heading";
const DEEPEST_TITLE: u8 = 6;
const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";
const ODD_NUMBERS: [&[u8]; 3] = [b"NaN", b"Infinity", b"-Infinity"];
const NO_VALUE: &[u8] = b"null";
const ATTACHED: &str = "attached to this cell and not read";

#[derive(Deserialize)]
struct NotebookCell {
    #[serde(default)]
    cell_type: Option<String>,
    #[serde(default, alias = "input")]
    source: Option<NotebookSource>,
    #[serde(default)]
    outputs: Option<NotebookOutputs>,
    #[serde(default)]
    level: Option<u8>,
    #[serde(default, deserialize_with = "meant")]
    attachments: Option<AttachedNames>,
}

#[derive(Default)]
struct NotebookCells {
    pieces: Vec<Piece>,
    bytes: usize,
    over: Option<&'static str>,
}

impl NotebookCells {
    fn take(&mut self, found: Vec<Piece>) {
        for piece in found {
            self.bytes = self.bytes.saturating_add(piece.text.len());
            let many = (self.pieces.len() >= MOST_PIECES).then_some(TOO_MANY_PIECES);
            self.over = self.over.or(many).or_else(|| (self.bytes > MOST_TEXT).then_some(TOO_MUCH_TEXT));
            if self.over.is_none() {
                self.pieces.push(piece);
            }
        }
    }

    fn finished(self) -> Result<Vec<Piece>, ConvertFault> {
        self.over.map_or(Ok(self.pieces), |over| Err(ConvertFault::Refused(over.to_owned())))
    }
}

impl<'de> Visitor<'de> for NotebookCells {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a sequence")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self, A::Error> {
        while let Some(cell) = seq.next_element::<NotebookObject<NotebookCell>>()? {
            self.take(read(&cell.held));
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for NotebookCells {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(Self::default())
    }
}

#[derive(Deserialize)]
struct NotebookSheet {
    #[serde(default)]
    cells: Option<NotebookCells>,
}

#[derive(Default)]
struct NotebookSheets(NotebookCells);

impl<'de> Visitor<'de> for NotebookSheets {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a sequence")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self, A::Error> {
        while let Some(sheet) = seq.next_element::<NotebookObject<NotebookSheet>>()? {
            let cells = sheet.held.cells.unwrap_or_default();
            self.0.over = self.0.over.or(cells.over);
            self.0.take(cells.pieces);
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for NotebookSheets {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(Self::default())
    }
}

#[derive(Deserialize)]
struct Notebook {
    #[serde(default)]
    cells: Option<NotebookCells>,
    #[serde(default)]
    worksheets: Option<NotebookSheets>,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let unread = |error: serde_json::Error| ConvertFault::Refused(format!("{NO_NOTEBOOK}: {error}"));
    let written = bytes.strip_prefix(UTF8_MARK).unwrap_or(bytes);
    let parsed = serde_json::from_slice::<NotebookObject<Notebook>>(written);
    let notebook =
        parsed.or_else(|_strict| serde_json::from_slice(&without_odd_numbers(written))).map_err(unread)?.held;
    let mut cells = notebook.cells.unwrap_or_default();
    let sheets = notebook.worksheets.unwrap_or_default().0;
    cells.over = cells.over.or(sheets.over);
    cells.take(sheets.pieces);
    cells.finished()
}

fn without_odd_numbers(written: &[u8]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(written.len());
    let (mut rest, mut quoted) = (written, false);
    while let [byte, after @ ..] = rest {
        let odd = ODD_NUMBERS.iter().find(|odd| !quoted && rest.starts_with(odd));
        if let Some(odd) = odd {
            kept.extend(NO_VALUE);
            rest = rest.get(odd.len()..).unwrap_or_default();
            continue;
        }
        kept.push(*byte);
        rest = after;
        if let ([escaped, behind @ ..], true, b'\\') = (rest, quoted, byte) {
            kept.push(*escaped);
            rest = behind;
        }
        quoted = quoted != (*byte == b'"');
    }
    kept
}

fn read(cell: &NotebookCell) -> Vec<Piece> {
    let source = cell.source.as_ref().map_or("", |source| source.0.text.as_str());
    let mut read = match cell.cell_type.as_deref().unwrap_or_default() {
        WRITTEN => pieces(&markdown(source)).into_iter().flat_map(fitted).collect(),
        TITLE => said(Kind::Heading(cell.level.unwrap_or(1).clamp(1, DEEPEST_TITLE)), source),
        UNFORMATTED => said(Kind::Paragraph, source),
        PROGRAM => {
            let shown = cell.outputs.iter().flat_map(|outputs| &outputs.shown);
            said(Kind::Code, source).into_iter().chain(shown.cloned()).collect()
        }
        _ => Vec::new(),
    };
    read.extend(attached(cell));
    read
}

fn attached(cell: &NotebookCell) -> Vec<Piece> {
    let names = cell.attachments.as_ref().map_or_else(String::new, |attached| attached.0.join(", "));
    if names.is_empty() { Vec::new() } else { said(Kind::Paragraph, &format!("[{ATTACHED}: {names}]")) }
}
