use std::fmt;
use std::marker::PhantomData;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, Error, MapAccess, SeqAccess, Visitor};
use sift_core::markup::markdown;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::blocks::{MOST_PIECES, MOST_TEXT, TOO_MANY_PIECES, TOO_MUCH_TEXT};
use crate::fault::ConvertFault;
use crate::layout::pieces;

const NO_NOTEBOOK: &str = "is not a notebook that can be read";
const WRITTEN: &str = "markdown";
const PROGRAM: &str = "code";
const UNFORMATTED: &str = "raw";
const TITLE: &str = "heading";
const DEEPEST_TITLE: u8 = 6;
const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";
const MOST_SHOWN: usize = 256 << 10;
const OUTPUT_CUT: &str = "[the output goes on: sift keeps the first 256 KiB of a cell's outputs]";
const PIECE_ROOM: usize = 512 << 10;
const LINE_ENDS: [char; 2] = ['\r', '\n'];

struct NotebookObject<T> {
    held: T,
}

struct NotebookKeys<T> {
    kind: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for NotebookObject<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(NotebookKeys { kind: PhantomData })
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for NotebookKeys<T> {
    type Value = NotebookObject<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(|held| NotebookObject { held })
    }
}

#[derive(Default)]
struct NotebookText {
    text: String,
    room: Option<usize>,
    cut: bool,
}

impl NotebookText {
    fn take(&mut self, more: &str) {
        let room = self.room.map_or(usize::MAX, |room| room.saturating_sub(self.text.len()));
        let kept = more.get(..more.floor_char_boundary(room)).unwrap_or_default();
        self.cut = self.cut || kept.len() < more.len();
        self.text.push_str(kept);
    }
}

impl<'de> Visitor<'de> for NotebookText {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a text or its lines")
    }

    fn visit_str<E: Error>(mut self, v: &str) -> Result<Self, E> {
        self.take(v);
        Ok(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self, A::Error> {
        while let Some(line) = seq.next_element::<String>()? {
            self.take(&line);
        }
        Ok(self)
    }
}

struct NotebookSource(NotebookText);

impl<'de> Deserialize<'de> for NotebookSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotebookText::default()).map(Self)
    }
}

struct NotebookShown(NotebookText);

impl<'de> Deserialize<'de> for NotebookShown {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NotebookText { room: Some(MOST_SHOWN), ..NotebookText::default() }).map(Self)
    }
}

#[derive(Deserialize)]
struct NotebookData {
    #[serde(default, rename = "text/plain")]
    plain: Option<NotebookShown>,
}

#[derive(Deserialize)]
struct NotebookOutput {
    #[serde(default)]
    text: Option<NotebookShown>,
    #[serde(default)]
    data: Option<NotebookObject<NotebookData>>,
    #[serde(default)]
    ename: Option<String>,
    #[serde(default)]
    evalue: Option<String>,
}

struct NotebookOutputs {
    shown: Vec<String>,
    room: usize,
    cut: bool,
}

impl NotebookOutputs {
    fn take(&mut self, output: &NotebookOutput) {
        let raised = [output.ename.as_deref(), output.evalue.as_deref()];
        let raised: Vec<&str> = raised.into_iter().flatten().filter(|part| !part.is_empty()).collect();
        let shown = output.data.as_ref().and_then(|data| data.held.plain.as_ref());
        let printed = output.text.as_ref().or(shown);
        let text = printed.map_or_else(|| raised.join(": "), |printed| printed.0.text.clone());
        if self.cut || text.trim().is_empty() {
            return;
        }
        self.cut = printed.is_some_and(|printed| printed.0.cut) || text.len() > self.room;
        let kept = if self.cut { lined(&text, self.room) } else { text.as_str() };
        self.room = self.room.saturating_sub(kept.len());
        self.shown.push(if self.cut { format!("{}\n{OUTPUT_CUT}", kept.trim_end()) } else { kept.to_owned() });
    }
}

fn lined(text: &str, room: usize) -> &str {
    let head = text.get(..text.floor_char_boundary(room)).unwrap_or_default();
    head.rfind('\n').and_then(|end| head.get(..=end)).unwrap_or(head)
}

impl<'de> Visitor<'de> for NotebookOutputs {
    type Value = Self;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a sequence")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Self, A::Error> {
        while let Some(output) = seq.next_element::<NotebookObject<NotebookOutput>>()? {
            self.take(&output.held);
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for NotebookOutputs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(Self { shown: Vec::new(), room: MOST_SHOWN, cut: false })
    }
}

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
    let notebook = serde_json::from_slice::<NotebookObject<Notebook>>(written).map_err(unread)?.held;
    let mut cells = notebook.cells.unwrap_or_default();
    let sheets = notebook.worksheets.unwrap_or_default().0;
    cells.over = cells.over.or(sheets.over);
    cells.take(sheets.pieces);
    cells.finished()
}

fn read(cell: &NotebookCell) -> Vec<Piece> {
    let source = cell.source.as_ref().map_or("", |source| source.0.text.as_str());
    match cell.cell_type.as_deref().unwrap_or_default() {
        WRITTEN => pieces(&markdown(source)).into_iter().flat_map(fitted).collect(),
        TITLE => said(Kind::Heading(cell.level.unwrap_or(1).clamp(1, DEEPEST_TITLE)), source),
        UNFORMATTED => said(Kind::Paragraph, source),
        PROGRAM => {
            let shown = cell.outputs.iter().flat_map(|outputs| &outputs.shown);
            said(Kind::Code, source).into_iter().chain(shown.flat_map(|text| said(Kind::Code, text))).collect()
        }
        _ => Vec::new(),
    }
}

fn fitted(piece: Piece) -> Vec<Piece> {
    if piece.text.len() > PIECE_ROOM { said(piece.kind, &piece.text) } else { vec![piece] }
}

fn said(kind: Kind, text: &str) -> Vec<Piece> {
    let mut rest = text.trim_matches(LINE_ENDS).trim_end();
    let mut parts = Vec::new();
    while rest.len() > PIECE_ROOM {
        let (part, after) = rest.split_at_checked(lined(rest, PIECE_ROOM).len()).unwrap_or((rest, ""));
        parts.push(part.trim_end_matches(LINE_ENDS));
        rest = after;
    }
    parts.push(rest);
    let kept = parts.into_iter().filter(|part| !part.trim().is_empty());
    kept.map(|part| Piece { kind, text: part.to_owned(), place: None, marked: false }).collect()
}
