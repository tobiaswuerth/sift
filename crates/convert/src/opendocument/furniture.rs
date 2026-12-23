use std::collections::BTreeSet;
use std::io::Read;

use sift_core::text::Kind;

use super::flow::OpenFlow;
use super::held::HeldText;
use super::label::OpenSaid;
use super::styles::OpenStyles;
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const PAGE_HEADERS: &[&str] = &["header", "header-left", "header-first"];
const PAGE_FOOTERS: &[&str] = &["footer", "footer-left", "footer-first"];
const FURNITURE_UNREAD: &str = "The headers and footers of this file could not be read";

#[derive(Default)]
pub(super) struct ToldOnce {
    seen: BTreeSet<String>,
    pub(super) told: Blocks,
}

#[derive(Default)]
pub(super) struct PageFurniture {
    pub(super) headers: ToldOnce,
    pub(super) footers: ToldOnce,
}

impl PageFurniture {
    pub(super) fn unread(fault: &ConvertFault) -> Result<Self, ConvertFault> {
        let mut furniture = Self::default();
        furniture.footers.told.add(Kind::Paragraph, &format!("{FURNITURE_UNREAD}: {fault}"))?;
        Ok(furniture)
    }

    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::OpenStyle, "master-page") {
                self.read_page(events, styles)?;
            } else {
                events.skip()?;
            }
        }
        Ok(())
    }

    fn read_page<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            match self.place(&child) {
                Some(place) => place.read(events, styles)?,
                None => events.skip()?,
            }
        }
        Ok(())
    }

    fn place(&mut self, element: &Tag) -> Option<&mut ToldOnce> {
        let shown = element.attribute(Namespace::OpenStyle, "display") != Some("false");
        if element.space() != Namespace::OpenStyle || !shown {
            return None;
        }
        if PAGE_HEADERS.contains(&element.name()) {
            return Some(&mut self.headers);
        }
        PAGE_FOOTERS.contains(&element.name()).then_some(&mut self.footers)
    }
}

impl ToldOnce {
    fn read<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        let mut found = |said: OpenSaid, text: &str| {
            if let OpenSaid::Words(kind) = said
                && self.seen.insert(text.trim().to_owned())
            {
                self.told.add(kind, text)?;
            }
            Ok(())
        };
        OpenFlow::new(styles, &HeldText::default(), &mut found).read(events)
    }
}
