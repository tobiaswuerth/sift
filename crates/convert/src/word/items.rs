use std::mem;

use sift_core::text::Kind;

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
}

pub(super) enum Item {
    Paragraph(Paragraph),
    Table(WordTable),
}

pub(super) struct Paragraph {
    pub(super) kind: Kind,
    pub(super) parts: Vec<String>,
    pub(super) text: String,
    pub(super) attachments: Vec<Attachment>,
    pub(super) before: bool,
    pub(super) after: bool,
}

impl Paragraph {
    pub(super) const fn new() -> Self {
        Self {
            kind: Kind::Paragraph,
            parts: Vec::new(),
            text: String::new(),
            attachments: Vec::new(),
            before: false,
            after: false,
        }
    }

    pub(super) fn write(&mut self, text: &str) {
        self.text.push_str(text);
    }

    pub(super) fn turn(&mut self) {
        self.parts.push(mem::take(&mut self.text));
    }

    pub(super) fn describe(&mut self, alternative: &str) {
        if self.text.chars().last().is_some_and(|letter| !letter.is_whitespace()) {
            self.text.push(' ');
        }
        self.text.push_str(alternative);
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
