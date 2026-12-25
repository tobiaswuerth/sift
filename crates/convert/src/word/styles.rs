use std::collections::BTreeMap;
use std::io::Read;
use std::iter;

use sift_core::text::Kind;

use crate::fault::ConvertFault;
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::{Events, Namespace, Tag};
use crate::raised::RunHeight;

use super::numbering::{ListPlace, figure};

const STYLE_PART: &str = "styles";
const PARAGRAPH_STYLE: &str = "paragraph";
const CHARACTER_STYLE: &str = "character";
const TITLE_STYLE: &str = "title";
const HEADING_STYLE: &str = "heading";
const HEADING_LEVELS: u8 = 6;
const OUTLINE_LEVELS: u8 = 10;
const NO_LIST: u32 = 0;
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
    list: Option<u32>,
    level: Option<u32>,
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
                return self.enlist(events);
            }
            _ => {}
        }
        events.skip()
    }

    pub(super) fn kind(self) -> Kind {
        match self.outline {
            Some(Outline::Heading(level)) => Kind::Heading(level),
            _ if self.place().is_some() => Kind::Item,
            _ => Kind::Paragraph,
        }
    }

    pub(super) fn place(self) -> Option<ListPlace> {
        let list = self.list.filter(|list| *list != NO_LIST)?;
        Some(ListPlace { list, level: self.level.unwrap_or(0) })
    }

    fn enlist<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::Word, "numId") {
                self.list = figure(&child, "val");
            } else if child.is(Namespace::Word, "ilvl") {
                self.level = figure(&child, "val");
            }
            events.skip()?;
        }
        Ok(())
    }

    pub(super) fn breaks_before(self) -> bool {
        self.before == Some(true)
    }

    fn under(self, base: Self) -> Self {
        Self {
            outline: self.outline.or(base.outline),
            list: self.list.or(base.list),
            level: self.level.or_else(|| base.level.filter(|_| self.list.is_none())),
            before: self.before.or(base.before),
        }
    }
}

fn outline(value: Option<&str>) -> Option<Outline> {
    let written = value?.trim();
    let level = (0..OUTLINE_LEVELS).find(|level| written == level.to_string())?;
    Some(level.checked_add(1).filter(|level| *level <= HEADING_LEVELS).map_or(Outline::Body, Outline::Heading))
}

fn named(name: &str) -> Option<Outline> {
    let lowered = name.trim().to_ascii_lowercase();
    if lowered == TITLE_STYLE {
        return Some(Outline::Heading(1));
    }
    (1..=HEADING_LEVELS).find(|level| lowered == format!("{HEADING_STYLE} {level}")).map(Outline::Heading)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Visibility {
    Shown,
    Hidden,
}

impl Visibility {
    pub(super) fn of(vanish: &Tag) -> Self {
        if vanish.on(Namespace::Word, "val") { Self::Hidden } else { Self::Shown }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct RunLook {
    pub(super) sight: Option<Visibility>,
    pub(super) height: Option<RunHeight>,
}

impl RunLook {
    pub(super) fn note(&mut self, child: &Tag) {
        if child.is(Namespace::Word, "vanish") {
            self.sight = Some(Visibility::of(child));
        } else if child.is(Namespace::Word, "vertAlign") {
            self.height = Some(RunHeight::of(child.attribute(Namespace::Word, "val")));
        }
    }

    pub(super) fn under(self, base: Self) -> Self {
        Self { sight: self.sight.or(base.sight), height: self.height.or(base.height) }
    }
}

#[derive(Default)]
struct Style {
    format: ParagraphFormat,
    look: RunLook,
    based: Option<String>,
}

#[derive(Default)]
pub(super) struct ParagraphStyles {
    styles: BTreeMap<String, Style>,
}

impl ParagraphStyles {
    pub(super) fn read(package: &mut OfficeFile<'_>, relations: &Relations) -> Result<Self, ConvertFault> {
        let mut table = Self::default();
        let Some(path) = relations.first(STYLE_PART)? else { return Ok(table) };
        let Some(mut events) = package.find(path)? else { return Ok(table) };
        events.root()?;
        while let Some(child) = events.child()? {
            let kind = child.attribute(Namespace::Word, "type").unwrap_or(PARAGRAPH_STYLE);
            match child.attribute(Namespace::Word, "styleId").filter(|_| child.is(Namespace::Word, "style")) {
                Some(id) if kind == PARAGRAPH_STYLE => table.add(id, style(&mut events)?)?,
                Some(id) if kind == CHARACTER_STYLE => {
                    table.add(id, Style { format: ParagraphFormat::default(), ..style(&mut events)? })?;
                }
                _ => events.skip()?,
            }
        }
        Ok(table)
    }

    pub(super) fn format(&self, style: Option<&str>, own: ParagraphFormat) -> ParagraphFormat {
        self.chain(style).fold(own, |format, base| format.under(base.format))
    }

    pub(super) fn look(&self, style: Option<&str>) -> RunLook {
        self.chain(style).fold(RunLook::default(), |look, base| look.under(base.look))
    }

    fn chain(&self, style: Option<&str>) -> impl Iterator<Item = &Style> {
        let found = |id: Option<&str>| id.and_then(|id| self.styles.get(id));
        iter::successors(found(style), move |child| found(child.based.as_deref())).take(MOST_BASES)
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
            "rPr" if child.space() == Namespace::Word => {
                style.look = told_look(events)?;
                continue;
            }
            _ => {}
        }
        events.skip()?;
    }
    style.format.outline = style.format.outline.or(name);
    Ok(style)
}

fn told_look<R: Read>(events: &mut Events<R>) -> Result<RunLook, ConvertFault> {
    let mut look = RunLook::default();
    while let Some(child) = events.child()? {
        look.note(&child);
        events.skip()?;
    }
    Ok(look)
}

fn read_format<R: Read>(events: &mut Events<R>, format: &mut ParagraphFormat) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        format.read(events, &child)?;
    }
    Ok(())
}
