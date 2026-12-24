use std::mem;
use std::rc::Rc;

use sift_core::text::Kind;

use super::form::FieldTrail;
use super::numbering::ListPlace;
use super::styles::Visibility;
use crate::numbers::led;
use crate::raised::RunHeight;
use crate::table::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteKind {
    Foot,
    End,
}

impl NoteKind {
    pub(super) const fn part(self) -> &'static str {
        match self {
            Self::Foot => "footnotes",
            Self::End => "endnotes",
        }
    }

    pub(super) const fn element(self) -> &'static str {
        match self {
            Self::Foot => "footnote",
            Self::End => "endnote",
        }
    }
}

pub(super) struct NoteMark {
    pub(super) kind: NoteKind,
    pub(super) id: String,
}

pub(super) enum Attachment {
    Note(NoteMark),
    TextBox(Vec<Item>),
    Picture(String),
    Shown(Rc<str>),
    Enclosed(Rc<str>),
}

pub(super) enum Item {
    Paragraph(Paragraph),
    Table(WordTable),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ParagraphMark {
    Shown,
    Hidden,
    Removed,
}

pub(super) struct Paragraph {
    pub(super) kind: Kind,
    pub(super) place: Option<ListPlace>,
    pub(super) mark: ParagraphMark,
    pub(super) height: RunHeight,
    pub(super) parts: Vec<String>,
    pub(super) text: String,
    pub(super) attachments: Vec<Attachment>,
    pub(super) before: bool,
    pub(super) closes: bool,
    pub(super) sight: Visibility,
    pub(super) fields: FieldTrail,
}

impl Paragraph {
    pub(super) const fn new() -> Self {
        Self {
            kind: Kind::Paragraph,
            place: None,
            mark: ParagraphMark::Shown,
            height: RunHeight::Level,
            parts: Vec::new(),
            text: String::new(),
            attachments: Vec::new(),
            before: false,
            closes: false,
            sight: Visibility::Shown,
            fields: FieldTrail::new(),
        }
    }

    pub(super) fn joined(self) -> Self {
        let Self { parts, text, attachments, .. } = self;
        Self { parts, text, attachments, ..Self::new() }
    }

    pub(super) fn write(&mut self, text: &str) {
        if self.fields.conceals() {
            return;
        }
        let text = self.height.written(&self.text, text);
        self.text.push_str(&text);
    }

    pub(super) fn shows(&self) -> bool {
        self.parts.iter().chain([&self.text]).any(|part| !part.trim().is_empty())
    }

    pub(super) fn lead(&mut self, label: Option<String>) {
        let mut parts = self.parts.iter_mut().chain([&mut self.text]);
        if let Some(first) = parts.find(|part| !part.trim().is_empty()) {
            *first = led(label, mem::take(first));
        }
    }

    pub(super) fn turn(&mut self) {
        self.parts.push(mem::take(&mut self.text));
    }

    pub(super) fn attach(&mut self, attachment: Attachment) {
        self.attachments.push(attachment);
    }
}

pub(super) struct WordRow {
    pub(super) cells: Vec<Cell>,
    pub(super) turns: u32,
    pub(super) attachments: Vec<Attachment>,
}

pub(super) struct WordTable {
    pub(super) rows: Vec<WordRow>,
}
