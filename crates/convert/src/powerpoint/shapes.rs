use std::io::Read;

use sift_core::place::Place;
use sift_core::text::Kind;

use super::layouts::{FURNITURE, SlideBox, SlideLayout};
use super::text::{lines, tables};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::office::illustrations::Illustrations;
use crate::office::package::Relations;
use crate::office::xml::{Events, Namespace, Tag};
use crate::slide::{NOTES_PREFIX, Voice};

const SHAPES: [&str; 5] = ["sp", "pic", "graphicFrame", "grpSp", "cxnSp"];
const LABELS: [&str; 5] = ["nvSpPr", "nvPicPr", "nvGraphicFramePr", "nvGrpSpPr", "nvCxnSpPr"];
const FILLED: [&str; 2] = ["blipFill", "spPr"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShapeRole {
    Body,
    Heading(u8),
    Unshown,
}

struct Label {
    hidden: bool,
    described: Option<String>,
    role: ShapeRole,
    held: Option<SlideBox>,
}

impl Label {
    fn is_seen(&self) -> bool {
        !self.hidden && self.role != ShapeRole::Unshown
    }
}

pub(super) struct Page<'b> {
    pub(super) blocks: &'b mut Blocks,
    pub(super) pictures: &'b mut Illustrations,
    pub(super) relations: &'b Relations,
    pub(super) layout: &'b SlideLayout,
    pub(super) number: u32,
    pub(super) voice: Voice,
}

impl Page<'_> {
    fn show(&mut self, part: &str) {
        if self.voice == Voice::Slide {
            self.pictures.show(part);
        }
    }

    fn add(&mut self, kind: Kind, text: &str) -> Result<(), ConvertFault> {
        let body = text.trim();
        if body.is_empty() {
            return Ok(());
        }
        let voiced = match self.voice {
            Voice::Slide => body.to_owned(),
            Voice::Notes => format!("{NOTES_PREFIX}{body}"),
        };
        self.blocks.push(kind, &voiced, Place::Slide(self.number)).map(drop)
    }
}

pub(super) fn read_shapes<R: Read>(events: &mut Events<R>, page: &mut Page<'_>) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.space() == Namespace::Deck && SHAPES.contains(&child.name()) {
            read_shape(events, page)?;
        } else if let Some(part) = page.relations.picture(&child) {
            page.show(part);
            events.skip()?;
        } else if child.is(Namespace::Compatibility, "Fallback") {
            events.skip()?;
        } else {
            read_shapes(events, page)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inside {
    Label,
    Shape,
    Text,
    Graphic,
    Filling,
    Other,
}

struct Member {
    space: Namespace,
    names: &'static [&'static str],
    inside: Inside,
}

const MEMBERS: [Member; 6] = [
    Member { space: Namespace::Deck, names: &LABELS, inside: Inside::Label },
    Member { space: Namespace::Deck, names: &SHAPES, inside: Inside::Shape },
    Member { space: Namespace::Deck, names: &["txBody"], inside: Inside::Text },
    Member { space: Namespace::Drawing, names: &["graphic"], inside: Inside::Graphic },
    Member { space: Namespace::Deck, names: &FILLED, inside: Inside::Filling },
    Member { space: Namespace::Compatibility, names: &["AlternateContent"], inside: Inside::Filling },
];

fn inside(child: &Tag) -> Inside {
    let member = MEMBERS.iter().find(|member| member.space == child.space() && member.names.contains(&child.name()));
    member.map_or(Inside::Other, |member| member.inside)
}

fn read_shape<R: Read>(events: &mut Events<R>, page: &mut Page<'_>) -> Result<(), ConvertFault> {
    let mut label = Label { hidden: false, described: None, role: ShapeRole::Body, held: None };
    while let Some(child) = events.child()? {
        let inside = inside(&child);
        if inside == Inside::Label {
            read_label(events, &mut label)?;
            describe(page, &label)?;
        } else if label.is_seen() {
            read_inside(events, page, inside, &label)?;
        } else {
            events.skip()?;
        }
    }
    Ok(())
}

fn read_inside<R: Read>(
    events: &mut Events<R>,
    page: &mut Page<'_>,
    inside: Inside,
    label: &Label,
) -> Result<(), ConvertFault> {
    match inside {
        Inside::Shape => read_shape(events, page),
        Inside::Text => read_text(events, page, label),
        Inside::Graphic => read_tables(events, page),
        Inside::Filling => read_shapes(events, page),
        Inside::Label | Inside::Other => events.skip(),
    }
}

fn read_label<R: Read>(events: &mut Events<R>, label: &mut Label) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Deck, "cNvPr") {
            let named =
                |name: &str| child.attribute(Namespace::Unbound, name).map(str::trim).filter(|text| !text.is_empty());
            label.hidden = child.flagged(Namespace::Unbound, "hidden");
            label.described = named("descr").or_else(|| named("title")).map(str::to_owned);
            events.skip()?;
        } else if child.is(Namespace::Deck, "ph") {
            label.role = role(child.attribute(Namespace::Unbound, "type").unwrap_or_default());
            label.held = Some(SlideBox::of(&child));
            events.skip()?;
        } else {
            read_label(events, label)?;
        }
    }
    Ok(())
}

fn role(placeholder: &str) -> ShapeRole {
    match placeholder {
        "title" | "ctrTitle" => ShapeRole::Heading(1),
        "subTitle" => ShapeRole::Heading(2),
        other if FURNITURE.contains(&other) => ShapeRole::Unshown,
        _ => ShapeRole::Body,
    }
}

fn describe(page: &mut Page<'_>, label: &Label) -> Result<(), ConvertFault> {
    match &label.described {
        Some(described) if label.is_seen() && page.voice == Voice::Slide => page.add(Kind::Paragraph, described),
        _ => Ok(()),
    }
}

fn read_text<R: Read>(events: &mut Events<R>, page: &mut Page<'_>, label: &Label) -> Result<(), ConvertFault> {
    let usual = label.held.map_or_default(|held| page.layout.bullets(held).clone());
    lines(events, usual, &mut |line| {
        let kind = match label.role {
            ShapeRole::Heading(level) => Kind::Heading(level),
            ShapeRole::Body | ShapeRole::Unshown if line.bullet => Kind::Item,
            ShapeRole::Body | ShapeRole::Unshown => Kind::Paragraph,
        };
        page.add(kind, &line.text)
    })
}

fn read_tables<R: Read>(events: &mut Events<R>, page: &mut Page<'_>) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if !child.is(Namespace::Drawing, "tbl") {
            read_tables(events, page)?;
            continue;
        }
        for table in tables(events)? {
            page.add(Kind::Table, &table)?;
        }
    }
    Ok(())
}
