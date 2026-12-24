use std::collections::BTreeMap;
use std::io::Read;
use std::rc::Rc;

use super::bullets::BulletLevels;
use crate::fault::ConvertFault;
use crate::numbers::whole;
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::{Events, Namespace, Tag};

const ABOVE_A_SLIDE: [&str; 2] = ["slideLayout", "slideMaster"];
const MOST_LAYOUTS: usize = 1 << 9;
const MOST_BOXES_A_LAYOUT: usize = 1 << 6;
pub(super) const FURNITURE: [&str; 5] = ["sldImg", "sldNum", "hdr", "ftr", "dt"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SlideBox {
    Title,
    Body(u32),
    Furniture,
}

impl SlideBox {
    pub(super) fn of(placeholder: &Tag) -> Self {
        let named = |name: &str| placeholder.attribute(Namespace::Unbound, name).unwrap_or_default();
        match named("type") {
            "title" | "ctrTitle" => Self::Title,
            other if FURNITURE.contains(&other) => Self::Furniture,
            _ => Self::Body(whole(named("idx")).unwrap_or(0)),
        }
    }
}

struct StyledBox {
    held: SlideBox,
    bullets: BulletLevels,
}

#[derive(Default)]
pub(super) struct SlideLayout {
    boxes: Vec<StyledBox>,
    title: BulletLevels,
    body: BulletLevels,
}

impl SlideLayout {
    pub(super) fn bullets(&self, held: SlideBox) -> &BulletLevels {
        let same = || self.boxes.iter().find(|styled| styled.held == held);
        let alike = || self.boxes.iter().find(|styled| matches!(styled.held, SlideBox::Body(_)));
        match held {
            SlideBox::Title => same().map_or(&self.title, |styled| &styled.bullets),
            SlideBox::Body(_) | SlideBox::Furniture => {
                same().or_else(alike).map_or(&self.body, |styled| &styled.bullets)
            }
        }
    }

    fn read<R: Read>(events: &mut Events<R>, above: &Self) -> Result<Self, ConvertFault> {
        let mut own = Self::default();
        own.gather(events)?;
        own.title = own.title.over(above.bullets(SlideBox::Title));
        own.body = own.body.over(above.bullets(SlideBox::Body(0)));
        for styled in &mut own.boxes {
            let usual = if styled.held == SlideBox::Title { &own.title } else { &own.body };
            let bullets = std::mem::take(&mut styled.bullets);
            styled.bullets = bullets.over(usual);
        }
        Ok(own)
    }

    fn gather<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.space() != Namespace::Deck {
                events.skip()?;
                continue;
            }
            match child.name() {
                "cSld" | "spTree" | "grpSp" | "txStyles" => self.gather(events)?,
                "titleStyle" => self.title = BulletLevels::read(events)?,
                "bodyStyle" => self.body = BulletLevels::read(events)?,
                "sp" if self.boxes.len() < MOST_BOXES_A_LAYOUT => self.boxes.extend(StyledBox::read(events)?),
                _ => events.skip()?,
            }
        }
        Ok(())
    }
}

impl StyledBox {
    fn read<R: Read>(events: &mut Events<R>) -> Result<Option<Self>, ConvertFault> {
        let mut styled = Self { held: SlideBox::Furniture, bullets: BulletLevels::default() };
        styled.gather(events)?;
        Ok(Some(styled).filter(|styled| styled.held != SlideBox::Furniture))
    }

    fn gather<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            match child.name() {
                "nvSpPr" | "nvPr" | "txBody" if child.space() == Namespace::Deck => self.gather(events)?,
                "lstStyle" if child.space() == Namespace::Drawing => self.bullets = BulletLevels::read(events)?,
                "ph" if child.space() == Namespace::Deck => {
                    self.held = SlideBox::of(&child);
                    events.skip()?;
                }
                _ => events.skip()?,
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct SlideLayouts {
    read: BTreeMap<String, Rc<SlideLayout>>,
}

impl SlideLayouts {
    pub(super) fn of_slide(
        &mut self,
        package: &mut OfficeFile<'_>,
        relations: &Relations,
    ) -> Result<Rc<SlideLayout>, ConvertFault> {
        self.above(package, relations, &ABOVE_A_SLIDE)
    }

    fn above(
        &mut self,
        package: &mut OfficeFile<'_>,
        relations: &Relations,
        kinds: &[&str],
    ) -> Result<Rc<SlideLayout>, ConvertFault> {
        let Some((kind, higher)) = kinds.split_first() else { return Ok(Rc::default()) };
        let Some(path) = relations.first(kind)? else { return Ok(Rc::default()) };
        if let Some(known) = self.read.get(path) {
            return Ok(Rc::clone(known));
        }
        if self.read.len() >= MOST_LAYOUTS {
            return Ok(Rc::default());
        }
        self.read.insert(path.to_owned(), Rc::default());
        let own = package.relations(path)?;
        let above = self.above(package, &own, higher)?;
        let Some(mut events) = package.find(path)? else { return Ok(Rc::default()) };
        events.root()?;
        let layout = Rc::new(SlideLayout::read(&mut events, &above)?);
        self.read.insert(path.to_owned(), Rc::clone(&layout));
        Ok(layout)
    }
}
