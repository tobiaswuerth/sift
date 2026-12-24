use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::iter;

use super::lists::OpenNumbering;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_OPEN_STYLES: usize = 1 << 16;
const MOST_PARENTS: usize = 16;

struct Unseen {
    properties: &'static str,
    space: Namespace,
    name: &'static str,
    value: &'static str,
}

const UNSEEN: &[Unseen] = &[
    Unseen { properties: "table-properties", space: Namespace::OpenTable, name: "display", value: "false" },
    Unseen { properties: "drawing-page-properties", space: Namespace::OpenDeck, name: "visibility", value: "hidden" },
    Unseen { properties: "text-properties", space: Namespace::OpenText, name: "display", value: "none" },
];

#[derive(Clone, Copy)]
pub(super) enum StyleFamily {
    Table,
    Page,
    Paragraph,
    Span,
}

impl StyleFamily {
    const fn name(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Page => "drawing-page",
            Self::Paragraph => "paragraph",
            Self::Span => "text",
        }
    }

    const fn space(self) -> Namespace {
        match self {
            Self::Table => Namespace::OpenTable,
            Self::Page => Namespace::OpenDrawing,
            Self::Paragraph | Self::Span => Namespace::OpenText,
        }
    }
}

#[derive(Default)]
pub(super) struct OpenStyles {
    unseen: BTreeSet<String>,
    pub(super) numbering: OpenNumbering,
}

struct OpenStyle {
    key: String,
    parent: String,
    unseen: Option<bool>,
}

impl OpenStyles {
    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(OpenStyle { key, parent, unseen }) = next_style(events, &mut self.numbering)? {
            if unseen.unwrap_or_else(|| self.unseen.contains(&parent)) && self.unseen.len() < MOST_OPEN_STYLES {
                self.unseen.insert(key);
            }
        }
        Ok(())
    }

    pub(super) fn read_common<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        let mut named = BTreeMap::new();
        while let Some(style) = next_style(events, &mut self.numbering)? {
            if named.len() < MOST_OPEN_STYLES {
                named.insert(style.key.clone(), style);
            }
        }
        for key in named.keys() {
            let mut chain = iter::successors(named.get(key), |style| named.get(&style.parent)).take(MOST_PARENTS);
            if chain.find_map(|style| style.unseen) == Some(true) {
                self.unseen.insert(key.clone());
            }
        }
        Ok(())
    }

    pub(super) fn hides(&self, family: StyleFamily, element: &Tag) -> bool {
        let style = element.attribute(family.space(), "style-name");
        style.is_some_and(|style| self.unseen.contains(&keyed(family.name(), style)))
    }
}

fn keyed(family: &str, name: &str) -> String {
    format!("{family}/{name}")
}

fn next_style<R: Read>(
    events: &mut Events<R>,
    numbering: &mut OpenNumbering,
) -> Result<Option<OpenStyle>, ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::OpenStyle, "style") {
            let named = |name: &str| child.attribute(Namespace::OpenStyle, name).unwrap_or_default();
            let of_family = |name: &str| keyed(named("family"), named(name));
            let (key, parent) = (of_family("name"), of_family("parent-style-name"));
            return Ok(Some(OpenStyle { key, parent, unseen: told_unseen(events)? }));
        }
        if OpenNumbering::is_scheme(&child) {
            numbering.read(events, &child)?;
        } else {
            events.skip()?;
        }
    }
    Ok(None)
}

fn told_unseen<R: Read>(events: &mut Events<R>) -> Result<Option<bool>, ConvertFault> {
    let mut told = None;
    while let Some(child) = events.child()? {
        for rule in UNSEEN.iter().filter(|rule| child.is(Namespace::OpenStyle, rule.properties)) {
            told = child.attribute(rule.space, rule.name).map(|value| value == rule.value).or(told);
        }
        events.skip()?;
    }
    Ok(told)
}
