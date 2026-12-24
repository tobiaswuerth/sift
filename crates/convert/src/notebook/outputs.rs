use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, SeqAccess, Visitor};
use sift_core::markup::markdown;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use super::texts::{MOST_SHOWN, NotebookObject, NotebookShown, meant, said};
use crate::blocks::lined;
use crate::blocks::noted;
use crate::html;
use crate::layout::pieces;
use crate::terminal::{last_written, uncoloured};

const OUTPUT_CUT: &str = "[the output goes on: sift keeps the first 256 KiB of a cell's outputs]";
const OUTPUT_UNREAD: &str = "an output of this cell cannot be read";
const OBJECT_OPENS: char = '<';
const OBJECT_CLOSES: char = '>';

#[derive(Deserialize)]
struct NotebookData {
    #[serde(default, rename = "text/plain", deserialize_with = "meant")]
    plain: Option<NotebookShown>,
    #[serde(default, rename = "text/html", deserialize_with = "meant")]
    web: Option<NotebookShown>,
    #[serde(default, rename = "text/markdown", deserialize_with = "meant")]
    written: Option<NotebookShown>,
    #[serde(default, rename = "text/latex", deserialize_with = "meant")]
    formula: Option<NotebookShown>,
}

#[derive(Default)]
struct FormedOutput {
    pieces: Vec<Piece>,
    cut: bool,
}

impl NotebookData {
    fn worded(&self) -> bool {
        let plain = self.plain.as_ref().map_or("", |plain| plain.0.text.trim());
        !(plain.is_empty() || (plain.starts_with(OBJECT_OPENS) && plain.ends_with(OBJECT_CLOSES)))
    }

    fn formed(&self) -> FormedOutput {
        let web = self.web.as_ref().filter(|web| !(web.0.cut && self.worded()));
        let web = web.map_or_else(FormedOutput::default, |web| match html::read(&web.0.text) {
            Ok(pieces) => FormedOutput { pieces, cut: web.0.cut },
            Err(fault) => FormedOutput { pieces: vec![noted(&format!("[{OUTPUT_UNREAD}: {fault}]"))], cut: web.0.cut },
        });
        let tabled = web.pieces.iter().any(|piece| piece.kind == Kind::Table);
        if tabled || (!web.pieces.is_empty() && !self.worded()) {
            return web;
        }
        if self.worded() {
            return FormedOutput::default();
        }
        let written = self
            .written
            .as_ref()
            .map(|written| FormedOutput { pieces: pieces(&markdown(&written.0.text)), cut: written.0.cut });
        let formula = || {
            self.formula.as_ref().map(|formula| FormedOutput {
                pieces: said(Kind::Paragraph, &formula.0.text).into_iter().collect(),
                cut: formula.0.cut,
            })
        };
        written.or_else(formula).unwrap_or_default()
    }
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

pub(super) struct NotebookOutputs {
    pub(super) shown: Vec<Piece>,
    room: usize,
    cut: bool,
}

impl NotebookOutputs {
    fn take(&mut self, output: &NotebookOutput) {
        if self.cut {
            return;
        }
        let data = output.data.as_ref().map(|data| &data.held).filter(|_| output.text.is_none());
        let formed = data.map_or_else(FormedOutput::default, NotebookData::formed);
        if formed.pieces.is_empty() {
            self.print(output);
            return;
        }
        self.show(formed.pieces);
        if formed.cut && !self.cut {
            self.stop();
        }
    }

    fn print(&mut self, output: &NotebookOutput) {
        let raised = [output.ename.as_deref(), output.evalue.as_deref()];
        let raised: Vec<&str> = raised.into_iter().flatten().filter(|part| !part.is_empty()).collect();
        let shown = output.data.as_ref().and_then(|data| data.held.plain.as_ref());
        let printed = output.text.as_ref().or(shown);
        let text = printed.map_or_else(|| raised.join(": "), |printed| printed.0.text.clone());
        let text = last_written(&uncoloured(&text));
        if text.trim().is_empty() {
            return;
        }
        self.cut = printed.is_some_and(|printed| printed.0.cut) || text.len() > self.room;
        let kept = if self.cut { lined(&text, self.room) } else { text.as_str() };
        self.room = self.room.saturating_sub(kept.len());
        let told = if self.cut { format!("{}\n{OUTPUT_CUT}", kept.trim_end()) } else { kept.to_owned() };
        self.shown.extend(said(Kind::Code, &told));
    }

    fn show(&mut self, formed: Vec<Piece>) {
        for piece in formed {
            if piece.text.len() > self.room {
                self.stop();
                return;
            }
            self.room = self.room.saturating_sub(piece.text.len());
            let kind = if matches!(piece.kind, Kind::Heading(_)) { Kind::Paragraph } else { piece.kind };
            self.shown.push(Piece { kind, ..piece });
        }
    }

    fn stop(&mut self) {
        self.cut = true;
        self.shown.push(noted(OUTPUT_CUT));
    }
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
