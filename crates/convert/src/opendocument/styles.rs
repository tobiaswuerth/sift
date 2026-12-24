use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::iter;

use super::lists::OpenNumbering;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_OPEN_STYLES: usize = 1 << 16;
const MOST_PARENTS: usize = 16;
const ABOVE: &str = "super";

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
    unseen: MarkedStyles,
    raised: MarkedStyles,
    pub(super) numbering: OpenNumbering,
}

#[derive(Default)]
struct MarkedStyles {
    names: BTreeSet<String>,
}

impl MarkedStyles {
    fn mark(&mut self, key: &str, told: Option<bool>, parent: &str) {
        if told.unwrap_or_else(|| self.names.contains(parent)) && self.names.len() < MOST_OPEN_STYLES {
            self.names.insert(key.to_owned());
        }
    }

    fn holds(&self, family: StyleFamily, element: &Tag) -> bool {
        let style = element.attribute(family.space(), "style-name");
        style.is_some_and(|style| self.names.contains(&keyed(family.name(), style)))
    }
}

#[derive(Default)]
struct OpenLook {
    unseen: Option<bool>,
    raised: Option<bool>,
}

struct OpenStyle {
    key: String,
    parent: String,
    look: OpenLook,
}

impl OpenStyles {
    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(OpenStyle { key, parent, look }) = next_style(events, &mut self.numbering)? {
            self.unseen.mark(&key, look.unseen, &parent);
            self.raised.mark(&key, look.raised, &parent);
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
            let chain = || iter::successors(named.get(key), |style| named.get(&style.parent)).take(MOST_PARENTS);
            self.unseen.mark(key, chain().find_map(|style| style.look.unseen), "");
            self.raised.mark(key, chain().find_map(|style| style.look.raised), "");
        }
        Ok(())
    }

    pub(super) fn hides(&self, family: StyleFamily, element: &Tag) -> bool {
        self.unseen.holds(family, element)
    }

    pub(super) fn raises(&self, element: &Tag) -> bool {
        self.raised.holds(StyleFamily::Span, element)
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
            return Ok(Some(OpenStyle { key, parent, look: read_look(events)? }));
        }
        if OpenNumbering::is_scheme(&child) {
            numbering.read(events, &child)?;
        } else {
            events.skip()?;
        }
    }
    Ok(None)
}

fn read_look<R: Read>(events: &mut Events<R>) -> Result<OpenLook, ConvertFault> {
    let mut look = OpenLook::default();
    while let Some(child) = events.child()? {
        for rule in UNSEEN.iter().filter(|rule| child.is(Namespace::OpenStyle, rule.properties)) {
            look.unseen = child.attribute(rule.space, rule.name).map(|value| value == rule.value).or(look.unseen);
        }
        if child.is(Namespace::OpenStyle, "text-properties") {
            look.raised = child.attribute(Namespace::OpenStyle, "text-position").map(is_above).or(look.raised);
        }
        events.skip()?;
    }
    Ok(look)
}

fn is_above(position: &str) -> bool {
    let position = position.trim();
    position.starts_with(ABOVE) || position.starts_with(|first: char| matches!(first, '1'..='9'))
}
