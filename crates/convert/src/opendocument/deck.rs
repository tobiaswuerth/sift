use std::io::Read;
use std::mem;

use sift_core::place::Place;
use sift_core::text::Kind;

use super::flow::OpenFlow;
use super::held::HeldText;
use super::inline::{OpenSaid, passed_over};
use super::label::OpenLabel;
use super::styles::{OpenStyles, StyleFamily};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};
use crate::slide::{NOTES_PREFIX, Voice};

const SLIDE_FURNITURE: &[&str] = &["page-number", "date-time", "header", "footer", "page"];

#[derive(Clone, Copy)]
enum SlideStanding {
    Title(u8),
    Body,
    Notes,
}

struct OpenSlide<'b> {
    blocks: &'b mut Blocks,
    number: u32,
    voice: Voice,
}

pub(super) fn read<R: Read>(
    events: &mut Events<R>,
    styles: &OpenStyles,
    blocks: &mut Blocks,
) -> Result<(), ConvertFault> {
    let mut number = 0_u32;
    while let Some(child) = events.child()? {
        if !child.is(Namespace::OpenDrawing, "page") {
            events.skip()?;
            continue;
        }
        number = number.saturating_add(1);
        if styles.hides(StyleFamily::Page, &child) {
            events.skip()?;
            continue;
        }
        OpenSlide { blocks: &mut *blocks, number, voice: Voice::Slide }.read(events, styles)?;
    }
    Ok(())
}

impl OpenSlide<'_> {
    fn read<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        let mut label = OpenLabel::default();
        while let Some(child) = events.child()? {
            if OpenLabel::named(&child) {
                label.read(events, &child)?;
                continue;
            }
            if child.is(Namespace::OpenDeck, "notes") {
                self.read_as(events, styles, Voice::Notes)?;
                continue;
            }
            if child.is(Namespace::OpenDrawing, "g") {
                self.read_as(events, styles, self.voice)?;
                continue;
            }
            let Some(standing) = standing(&child, self.voice).filter(|_| !passed_over(&child, styles)) else {
                events.skip()?;
                continue;
            };
            let mut found = |said, text: &str| self.say(standing, said, text);
            OpenFlow::new(styles, &HeldText::default(), &mut found).read(events)?;
        }
        label.told().map_or(Ok(()), |told| self.describe(&told))
    }

    fn read_as<R: Read>(
        &mut self,
        events: &mut Events<R>,
        styles: &OpenStyles,
        voice: Voice,
    ) -> Result<(), ConvertFault> {
        let outer = mem::replace(&mut self.voice, voice);
        let read = self.read(events, styles);
        self.voice = outer;
        read
    }

    fn describe(&mut self, told: &str) -> Result<(), ConvertFault> {
        if self.voice == Voice::Slide {
            self.blocks.push(Kind::Paragraph, told, Place::Slide(self.number))?;
        }
        Ok(())
    }

    fn say(&mut self, standing: SlideStanding, said: OpenSaid, text: &str) -> Result<(), ConvertFault> {
        let OpenSaid::Words(kind) = said else { return self.describe(text) };
        let body = text.trim();
        if body.is_empty() {
            return Ok(());
        }
        let place = Place::Slide(self.number);
        let pushed = match (standing, kind) {
            (SlideStanding::Notes, _) => self.blocks.push(kind, &format!("{NOTES_PREFIX}{body}"), place),
            (SlideStanding::Title(level), Kind::Paragraph) => self.blocks.push(Kind::Heading(level), body, place),
            (SlideStanding::Title(_) | SlideStanding::Body, _) => self.blocks.push(kind, body, place),
        };
        pushed.map(drop)
    }
}

fn standing(shape: &Tag, voice: Voice) -> Option<SlideStanding> {
    let class = shape.attribute(Namespace::OpenDeck, "class").unwrap_or_default();
    if SLIDE_FURNITURE.contains(&class) {
        return None;
    }
    Some(match (voice, class) {
        (Voice::Notes, _) => SlideStanding::Notes,
        (Voice::Slide, "title") => SlideStanding::Title(1),
        (Voice::Slide, "subtitle") => SlideStanding::Title(2),
        (Voice::Slide, _) => SlideStanding::Body,
    })
}
