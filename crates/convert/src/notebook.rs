use std::fmt;
use std::marker::PhantomData;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, MapAccess, Visitor};
use sift_core::markup::markdown;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::fault::ConvertFault;
use crate::layout::pieces;

const NO_NOTEBOOK: &str = "is not a notebook that can be read";
const WRITTEN: &str = "markdown";
const PROGRAM: &str = "code";
const UNFORMATTED: &str = "raw";
const TITLE: &str = "heading";
const DEEPEST_TITLE: u8 = 6;
const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";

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

#[derive(Deserialize)]
#[serde(untagged)]
enum NotebookText {
    Whole(String),
    Lines(Vec<String>),
}

#[derive(Deserialize)]
struct NotebookData {
    #[serde(default, rename = "text/plain")]
    plain: Option<NotebookText>,
}

#[derive(Deserialize)]
struct NotebookOutput {
    #[serde(default)]
    text: Option<NotebookText>,
    #[serde(default)]
    data: Option<NotebookObject<NotebookData>>,
    #[serde(default)]
    ename: Option<String>,
    #[serde(default)]
    evalue: Option<String>,
}

#[derive(Deserialize)]
struct NotebookCell {
    #[serde(default)]
    cell_type: Option<String>,
    #[serde(default, alias = "input")]
    source: Option<NotebookText>,
    #[serde(default)]
    outputs: Option<Vec<NotebookObject<NotebookOutput>>>,
    #[serde(default)]
    level: Option<u8>,
}

#[derive(Deserialize)]
struct NotebookSheet {
    #[serde(default)]
    cells: Option<Vec<NotebookObject<NotebookCell>>>,
}

#[derive(Deserialize)]
struct Notebook {
    #[serde(default)]
    cells: Option<Vec<NotebookObject<NotebookCell>>>,
    #[serde(default)]
    worksheets: Option<Vec<NotebookObject<NotebookSheet>>>,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let unread = |error: serde_json::Error| ConvertFault::Refused(format!("{NO_NOTEBOOK}: {error}"));
    let written = bytes.strip_prefix(UTF8_MARK).unwrap_or(bytes);
    let notebook = serde_json::from_slice::<NotebookObject<Notebook>>(written).map_err(unread)?.held;
    let sheets = notebook.worksheets.into_iter().flatten().filter_map(|sheet| sheet.held.cells);
    let cells = notebook.cells.into_iter().chain(sheets).flatten();
    Ok(cells.flat_map(|cell| read(&cell.held)).collect())
}

fn read(cell: &NotebookCell) -> Vec<Piece> {
    let source = cell.source.as_ref().map_or_default(joined);
    match cell.cell_type.as_deref().unwrap_or_default() {
        WRITTEN => pieces(&markdown(&source)),
        TITLE => said(Kind::Heading(cell.level.unwrap_or(1).clamp(1, DEEPEST_TITLE)), &source).into_iter().collect(),
        UNFORMATTED => said(Kind::Paragraph, &source).into_iter().collect(),
        PROGRAM => {
            let shown = cell.outputs.iter().flatten().map(|output| said(Kind::Code, &printed(&output.held)));
            said(Kind::Code, &source).into_iter().chain(shown.flatten()).collect()
        }
        _ => Vec::new(),
    }
}

fn printed(output: &NotebookOutput) -> String {
    let raised = [output.ename.as_deref(), output.evalue.as_deref()];
    let raised: Vec<&str> = raised.into_iter().flatten().filter(|part| !part.is_empty()).collect();
    let shown = output.data.as_ref().and_then(|data| data.held.plain.as_ref());
    output.text.as_ref().or(shown).map_or_else(|| raised.join(": "), joined)
}

fn joined(text: &NotebookText) -> String {
    match text {
        NotebookText::Whole(whole) => whole.clone(),
        NotebookText::Lines(lines) => lines.concat(),
    }
}

fn said(kind: Kind, text: &str) -> Option<Piece> {
    let body = text.trim_matches(['\r', '\n']).trim_end();
    (!body.trim().is_empty()).then(|| Piece { kind, text: body.to_owned(), place: None, marked: false })
}
