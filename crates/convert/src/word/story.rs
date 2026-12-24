use std::io::Read;

use crate::fault::ConvertFault;
use crate::office::budget::PartBudget;
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::{Events, Namespace, Tag};

use super::numbering::{ListStory, Numbering};
use super::styles::ParagraphStyles;

const RENDERED_MARK: &str = "lastRenderedPageBreak";
pub(super) const SECTION: &str = "sectPr";
const PASSED_OVER: [&str; 16] = [
    "del",
    "moveFrom",
    "pPrChange",
    "rPrChange",
    "tcPrChange",
    "trPrChange",
    "tblPrChange",
    "sectPrChange",
    "instrText",
    "delText",
    "delInstrText",
    "softHyphen",
    "rt",
    "tblPr",
    "tblGrid",
    "tblPrEx",
];
const PAGE_SECTIONS: [&str; 3] = ["nextPage", "oddPage", "evenPage"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Paging {
    Rendered,
    Explicit,
}

pub(super) struct PagePlan {
    pub(super) paging: Paging,
    pub(super) starts: Vec<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Story {
    Body(Paging),
    Aside,
}

#[derive(Clone, Copy)]
pub(super) struct Rules<'s> {
    pub(super) styles: &'s ParagraphStyles,
    pub(super) numbering: &'s Numbering,
    pub(super) relations: &'s Relations,
    pub(super) budget: &'s PartBudget,
    pub(super) story: Story,
    pub(super) counts: bool,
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

    pub(super) fn listed(self) -> ListStory {
        if self.story == Story::Aside { ListStory::Aside } else { ListStory::Body }
    }

    pub(super) fn noted(self) -> bool {
        self.story != Story::Aside
    }
}

pub(super) fn passed_over(element: &Tag) -> bool {
    let word = element.space() == Namespace::Word && PASSED_OVER.contains(&element.name());
    word || element.is(Namespace::Compatibility, "Fallback")
}

pub(super) fn planned(package: &mut OfficeFile<'_>, main: &str) -> Result<PagePlan, ConvertFault> {
    let mut events = package.part(main)?;
    events.root()?;
    let mut plan = PagePlan { paging: Paging::Explicit, starts: Vec::new() };
    survey(&mut events, &mut plan)?;
    Ok(plan)
}

fn survey<R: Read>(events: &mut Events<R>, plan: &mut PagePlan) -> Result<(), ConvertFault> {
    while plan.paging == Paging::Explicit
        && let Some(child) = events.child()?
    {
        if passed_over(&child) {
            events.skip()?;
        } else if child.is(Namespace::Word, RENDERED_MARK) {
            plan.paging = Paging::Rendered;
        } else if child.is(Namespace::Word, SECTION) {
            plan.starts.push(section_starts_page(events)?);
        } else {
            survey(events, plan)?;
        }
    }
    Ok(())
}

fn section_starts_page<R: Read>(events: &mut Events<R>) -> Result<bool, ConvertFault> {
    let mut starts = true;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "type") {
            starts = child.attribute(Namespace::Word, "val").is_none_or(|kind| PAGE_SECTIONS.contains(&kind));
        }
        events.skip()?;
    }
    Ok(starts)
}
