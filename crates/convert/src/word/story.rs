use crate::fault::ConvertFault;
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::{Event, Namespace};

use super::styles::ParagraphStyles;

const RENDERED_MARK: &str = "lastRenderedPageBreak";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Paging {
    Rendered,
    Explicit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Story {
    Body(Paging),
    Aside,
}

#[derive(Clone, Copy)]
pub(super) struct Rules<'s> {
    pub(super) styles: &'s ParagraphStyles,
    pub(super) relations: &'s Relations,
    pub(super) story: Story,
}

impl Rules<'_> {
    pub(super) const fn aside(self) -> Self {
        Self { story: Story::Aside, ..self }
    }

    pub(super) fn rendered(self) -> bool {
        self.story == Story::Body(Paging::Rendered)
    }

    pub(super) fn explicit(self) -> bool {
        self.story == Story::Body(Paging::Explicit)
    }

    pub(super) fn noted(self) -> bool {
        self.story != Story::Aside
    }
}

pub(super) fn paging(package: &mut OfficeFile<'_>, main: &str) -> Result<Paging, ConvertFault> {
    let mut events = package.part(main)?;
    events.root()?;
    let mut open = 1_usize;
    while open > 0 {
        match events.next()? {
            Event::Start(element) if element.is(Namespace::Word, RENDERED_MARK) => return Ok(Paging::Rendered),
            Event::Start(_) => open = open.saturating_add(1),
            Event::End => open = open.saturating_sub(1),
            Event::Text(_) => {}
        }
    }
    Ok(Paging::Explicit)
}
