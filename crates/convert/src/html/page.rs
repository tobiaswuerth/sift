use sift_core::text::Kind;
use sift_proto::block::Piece;

use super::elements::OpenElements;
use super::grid::Said;
use super::line::ShownLine;
use super::lists::ListNumbers;
use super::markup::Began;
use super::nesting::Nesting;
use super::shapes::{Effect, effect, is_void};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;
use crate::numbers::led;
use crate::raised::RunHeight;

const DIALOG: &str = "dialog";
const ALWAYS_SHOWN: &[&str] = &["html", "body"];

#[derive(Default)]
pub(super) struct Webpage {
    blocks: Blocks,
    line: ShownLine,
    kind: Option<Kind>,
    elements: OpenElements,
    lists: ListNumbers,
    title: String,
    tables: Nesting,
}

impl Webpage {
    pub(super) fn say(&mut self, said: &str) {
        if !self.elements.hides() {
            self.line.say(said, self.kind);
        }
    }

    pub(super) const fn shows(&self) -> bool {
        !self.elements.hides()
    }

    pub(super) fn open(&mut self, element: &Began<'_>) -> Result<(), ConvertFault> {
        self.elements.make_way_for(element.name);
        let found = effect(element.name);
        let empty = is_void(element.name) || element.closes_itself();
        let hides = !self.elements.hides() && (found == Effect::Skip || hidden(element));
        if hides && !empty {
            if within_a_line(found) {
                self.line.make_room(element.name);
            } else {
                self.end()?;
            }
            self.elements.hide(element.name);
            return Ok(());
        }
        if !empty {
            self.elements.push(element.name);
        }
        if hides || self.elements.hides() { Ok(()) } else { self.shape(found, element) }
    }

    fn shape(&mut self, found: Effect, element: &Began<'_>) -> Result<(), ConvertFault> {
        match found {
            Effect::Line => self.line.turn(),
            Effect::Picture => self.line.describe(element.attribute("alt").unwrap_or_default(), self.kind),
            Effect::Table => {
                self.end()?;
                self.tables.open();
            }
            Effect::Row => {
                self.end()?;
                let given = self.tables.end_row()?;
                self.show(given)?;
            }
            Effect::Cell => {
                self.end()?;
                self.tables.open_cell(element)?;
            }
            Effect::Break | Effect::Paragraph => {
                let begun = self.kind.filter(|_| self.line.is_blank());
                self.end()?;
                self.kind = begun.or_else(|| kind_of(found));
            }
            Effect::Heading(_) | Effect::Item | Effect::Code => {
                self.end()?;
                self.kind = kind_of(found);
            }
            Effect::Raised => self.line.height = RunHeight::Raised,
            Effect::Skip | Effect::Flows => {}
        }
        self.lists.enter(element);
        self.line.fonts.enter(element);
        Ok(())
    }

    pub(super) fn close(&mut self, name: &str) -> Result<(), ConvertFault> {
        if !self.elements.close(name) {
            return Ok(());
        }
        let done = match effect(name) {
            Effect::Table if self.tables.is_open() => self.unlay(),
            Effect::Cell => {
                self.end()?;
                self.tables.close_cell()
            }
            Effect::Break | Effect::Paragraph | Effect::Heading(_) | Effect::Item | Effect::Code | Effect::Row => {
                self.end()
            }
            Effect::Line => {
                self.line.turn();
                Ok(())
            }
            Effect::Raised => {
                self.line.height = RunHeight::Level;
                Ok(())
            }
            Effect::Table | Effect::Skip | Effect::Picture | Effect::Flows => Ok(()),
        };
        self.lists.leave(name);
        self.line.fonts.leave(name);
        done
    }

    pub(super) fn finish(mut self) -> Result<Vec<Piece>, ConvertFault> {
        while self.tables.is_open() {
            self.unlay()?;
        }
        self.end()?;
        Ok(self.blocks.finish())
    }

    fn end(&mut self) -> Result<(), ConvertFault> {
        let (kind, text) = (self.kind.take(), self.line.finish());
        if text.trim().is_empty() {
            return Ok(());
        }
        let text = led(self.lists.owed(kind).map(|number| format!("{number}.")), text);
        let given = self.tables.give(vec![Said { kind, text }])?;
        self.show(given)
    }

    fn show(&mut self, given: Vec<Said>) -> Result<(), ConvertFault> {
        for Said { kind, text } in given {
            let repeated = kind == Some(Kind::Heading(1)) && text.trim().eq_ignore_ascii_case(self.title.trim());
            if !repeated {
                self.blocks.add(kind.unwrap_or(Kind::Paragraph), &text)?;
            }
        }
        Ok(())
    }

    pub(super) fn entitle(&mut self, said: &str) -> Result<(), ConvertFault> {
        self.end()?;
        if !self.title.is_empty() {
            return Ok(());
        }
        let mut title = ShownLine::default();
        title.say(said, None);
        let title = title.finish();
        title.trim().clone_into(&mut self.title);
        self.blocks.add(Kind::Heading(1), &title).map(drop)
    }

    fn unlay(&mut self) -> Result<(), ConvertFault> {
        self.end()?;
        let given = self.tables.close()?;
        self.show(given)
    }
}

const fn kind_of(found: Effect) -> Option<Kind> {
    match found {
        Effect::Heading(level) => Some(Kind::Heading(level)),
        Effect::Item => Some(Kind::Item),
        Effect::Code => Some(Kind::Code),
        Effect::Paragraph => Some(Kind::Paragraph),
        Effect::Skip
        | Effect::Break
        | Effect::Table
        | Effect::Row
        | Effect::Cell
        | Effect::Line
        | Effect::Picture
        | Effect::Raised
        | Effect::Flows => None,
    }
}

const fn within_a_line(found: Effect) -> bool {
    matches!(found, Effect::Skip | Effect::Line | Effect::Picture | Effect::Raised | Effect::Flows)
}

fn hidden(element: &Began<'_>) -> bool {
    if ALWAYS_SHOWN.iter().any(|name| element.name.eq_ignore_ascii_case(name)) {
        return false;
    }
    let hides = |property: &str, values: &[&str]| {
        let value = element.declared(property).unwrap_or_default();
        values.iter().any(|hiding| value.eq_ignore_ascii_case(hiding))
    };
    let shut = element.name.eq_ignore_ascii_case(DIALOG) && element.attribute("open").is_none();
    shut || element.attribute("hidden").is_some()
        || hides("display", &["none"])
        || hides("visibility", &["hidden", "collapse"])
}
