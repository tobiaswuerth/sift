use std::collections::BTreeMap;
use std::io::Read;
use std::iter;

use sift_core::text::Kind;

use crate::fault::ConvertFault;
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::{Events, Namespace, Tag};

const STYLE_PART: &str = "styles";
const PARAGRAPH_STYLE: &str = "paragraph";
const TITLE_STYLE: &str = "title";
const HEADING_STYLE: &str = "heading";
const HEADING_LEVELS: u8 = 6;
const OUTLINE_LEVELS: u8 = 10;
const NO_LIST: &str = "0";
const MOST_STYLES: usize = 1 << 16;
const MOST_BASES: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outline {
    Heading(u8),
    Body,
}

#[derive(Clone, Copy, Default)]
pub(super) struct ParagraphFormat {
    outline: Option<Outline>,
    listed: Option<bool>,
    before: Option<bool>,
}

impl ParagraphFormat {
    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>, child: &Tag) -> Result<(), ConvertFault> {
        let value = child.attribute(Namespace::Word, "val");
        match child.name() {
            "outlineLvl" if child.space() == Namespace::Word => self.outline = outline(value),
            "pageBreakBefore" if child.space() == Namespace::Word => {
                self.before = Some(child.on(Namespace::Word, "val"));
            }
            "numPr" if child.space() == Namespace::Word => {
                self.listed = listed(events)?;
                return Ok(());
            }
            _ => {}
        }
        events.skip()
    }

    pub(super) fn kind(self) -> Kind {
        match self.outline {
            Some(Outline::Heading(level)) => Kind::Heading(level),
            _ if self.listed == Some(true) => Kind::Item,
            _ => Kind::Paragraph,
        }
    }

    pub(super) fn breaks_before(self) -> bool {
        self.before == Some(true)
    }

    fn under(self, base: Self) -> Self {
        Self {
            outline: self.outline.or(base.outline),
            listed: self.listed.or(base.listed),
            before: self.before.or(base.before),
        }
    }
}

fn outline(value: Option<&str>) -> Option<Outline> {
    let written = value?.trim();
    let level = (0..OUTLINE_LEVELS).find(|level| written == level.to_string())?;
    Some(level.checked_add(1).filter(|level| *level <= HEADING_LEVELS).map_or(Outline::Body, Outline::Heading))
}

fn listed<R: Read>(events: &mut Events<R>) -> Result<Option<bool>, ConvertFault> {
    let mut listed = None;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "numId") {
            listed = child.attribute(Namespace::Word, "val").map(|number| number.trim() != NO_LIST);
        }
        events.skip()?;
    }
    Ok(listed)
}

fn named(name: &str) -> Option<Outline> {
    let lowered = name.trim().to_ascii_lowercase();
    if lowered == TITLE_STYLE {
        return Some(Outline::Heading(1));
    }
    (1..=HEADING_LEVELS).find(|level| lowered == format!("{HEADING_STYLE} {level}")).map(Outline::Heading)
}

#[derive(Default)]
struct Style {
    format: ParagraphFormat,
    based: Option<String>,
}

#[derive(Default)]
pub(super) struct ParagraphStyles {
    styles: BTreeMap<String, Style>,
}

impl ParagraphStyles {
    pub(super) fn read(package: &mut OfficeFile<'_>, relations: &Relations) -> Result<Self, ConvertFault> {
        let mut table = Self::default();
        let Some(path) = relations.parts(STYLE_PART).next() else { return Ok(table) };
        let Some(mut events) = package.find(path)? else { return Ok(table) };
        events.root()?;
        while let Some(child) = events.child()? {
            let paragraph = child.attribute(Namespace::Word, "type").is_none_or(|kind| kind == PARAGRAPH_STYLE);
            match child.attribute(Namespace::Word, "styleId") {
                Some(id) if paragraph && child.is(Namespace::Word, "style") => table.add(id, style(&mut events)?)?,
                _ => events.skip()?,
            }
        }
        Ok(table)
    }

    pub(super) fn format(&self, style: Option<&str>, own: ParagraphFormat) -> ParagraphFormat {
        let found = |id: Option<&str>| id.and_then(|id| self.styles.get(id));
        let chain = iter::successors(found(style), |child| found(child.based.as_deref()));
        chain.take(MOST_BASES).fold(own, |format, base| format.under(base.format))
    }

    fn add(&mut self, id: &str, style: Style) -> Result<(), ConvertFault> {
        if self.styles.len() >= MOST_STYLES {
            return Err(ConvertFault::Refused("the file defines more styles than the converter reads".to_owned()));
        }
        self.styles.entry(id.to_owned()).or_insert(style);
        Ok(())
    }
}

fn style<R: Read>(events: &mut Events<R>) -> Result<Style, ConvertFault> {
    let mut style = Style::default();
    let mut name = None;
    while let Some(child) = events.child()? {
        let value = child.attribute(Namespace::Word, "val").map(str::to_owned);
        match child.name() {
            "name" if child.space() == Namespace::Word => name = value.as_deref().and_then(named),
            "basedOn" if child.space() == Namespace::Word => style.based = value,
            "pPr" if child.space() == Namespace::Word => {
                read_format(events, &mut style.format)?;
                continue;
            }
            _ => {}
        }
        events.skip()?;
    }
    style.format.outline = style.format.outline.or(name);
    Ok(style)
}

fn read_format<R: Read>(events: &mut Events<R>, format: &mut ParagraphFormat) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        format.read(events, &child)?;
    }
    Ok(())
}
