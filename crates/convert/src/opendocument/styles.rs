use std::collections::BTreeSet;
use std::io::Read;

use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_OPEN_STYLES: usize = 1 << 16;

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
}

impl OpenStyles {
    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if !child.is(Namespace::OpenStyle, "style") {
                events.skip()?;
                continue;
            }
            let named = |name: &str| child.attribute(Namespace::OpenStyle, name).unwrap_or_default();
            let key = keyed(named("family"), named("name"));
            if unseen(events)? && self.unseen.len() < MOST_OPEN_STYLES {
                self.unseen.insert(key);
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

fn unseen<R: Read>(events: &mut Events<R>) -> Result<bool, ConvertFault> {
    let mut found = false;
    while let Some(child) = events.child()? {
        let hides = |rule: &Unseen| {
            child.is(Namespace::OpenStyle, rule.properties)
                && child.attribute(rule.space, rule.name) == Some(rule.value)
        };
        found |= UNSEEN.iter().any(hides);
        events.skip()?;
    }
    Ok(found)
}
