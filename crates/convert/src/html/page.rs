use sift_core::text::Kind;
use sift_proto::block::Piece;

use super::entities::plain;
use super::grid::Said;
use super::markup::Began;
use super::nesting::Nesting;
use super::shapes::{Effect, effect, is_void};
use super::unshown::{Unshown, UnshownEnd};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;

const ALWAYS_SHOWN: &[&str] = &["html", "body"];

#[derive(Default)]
pub(super) struct Webpage {
    blocks: Blocks,
    text: String,
    gap: bool,
    kind: Option<Kind>,
    unshown: Option<Unshown>,
    title: String,
    tables: Nesting,
}

impl Webpage {
    pub(super) fn say(&mut self, said: &str) {
        if self.unshown.is_some() {
            return;
        }
        let plain = plain(said);
        if self.kind == Some(Kind::Code) {
            self.text.push_str(&plain);
        } else {
            plain.chars().for_each(|letter| spell(&mut self.text, &mut self.gap, letter));
        }
    }

    pub(super) const fn shows(&self) -> bool {
        self.unshown.is_none()
    }

    pub(super) fn open(&mut self, element: &Began<'_>) -> Result<(), ConvertFault> {
        if let Some(unshown) = &mut self.unshown {
            if unshown.opened(element.name) == UnshownEnd::NotYet {
                return Ok(());
            }
            self.unshown = None;
        }
        let found = effect(element.name);
        if found != Effect::Skip && !hidden(element) {
            return self.shape(found, element);
        }
        if is_void(element.name) || element.closes_itself() {
            return Ok(());
        }
        self.end()?;
        self.unshown = Some(Unshown::of(element.name));
        Ok(())
    }

    fn shape(&mut self, found: Effect, element: &Began<'_>) -> Result<(), ConvertFault> {
        match found {
            Effect::Line => {
                self.gap = false;
                self.text.push('\n');
            }
            Effect::Picture => self.say(element.attribute("alt").unwrap_or_default()),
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
            Effect::Break | Effect::Paragraph | Effect::Heading(_) | Effect::Item | Effect::Code => {
                self.end()?;
                self.kind = kind_of(found);
            }
            Effect::Skip | Effect::Flows => {}
        }
        Ok(())
    }

    pub(super) fn close(&mut self, name: &str) -> Result<(), ConvertFault> {
        if let Some(unshown) = &mut self.unshown {
            let end = unshown.closed(name);
            if end != UnshownEnd::NotYet {
                self.unshown = None;
            }
            if end != UnshownEnd::Before {
                return Ok(());
            }
        }
        match effect(name) {
            Effect::Table if self.tables.is_open() => self.unlay(),
            Effect::Cell => {
                self.end()?;
                self.tables.close_cell()
            }
            Effect::Break | Effect::Paragraph | Effect::Heading(_) | Effect::Item | Effect::Code | Effect::Row => {
                self.end()
            }
            Effect::Table | Effect::Skip | Effect::Line | Effect::Picture | Effect::Flows => Ok(()),
        }
    }

    pub(super) fn finish(mut self) -> Result<Vec<Piece>, ConvertFault> {
        while self.tables.is_open() {
            self.unlay()?;
        }
        self.end()?;
        Ok(self.blocks.finish())
    }

    fn end(&mut self) -> Result<(), ConvertFault> {
        self.gap = false;
        let said = Said { kind: self.kind.take(), text: std::mem::take(&mut self.text) };
        if said.text.trim().is_empty() {
            return Ok(());
        }
        let given = self.tables.give(vec![said])?;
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
        let (mut title, mut gap) = (String::new(), false);
        plain(said).chars().for_each(|letter| spell(&mut title, &mut gap, letter));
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
        | Effect::Flows => None,
    }
}

fn spell(text: &mut String, gap: &mut bool, letter: char) {
    if letter.is_whitespace() || letter == '\u{a0}' {
        *gap = !text.is_empty() && !text.ends_with('\n');
        return;
    }
    if std::mem::take(gap) {
        text.push(' ');
    }
    text.push(letter);
}

fn hidden(element: &Began<'_>) -> bool {
    if ALWAYS_SHOWN.iter().any(|name| element.name.eq_ignore_ascii_case(name)) {
        return false;
    }
    let styled = element.attribute("style").unwrap_or_default().to_ascii_lowercase().replace(' ', "");
    element.attribute("hidden").is_some() || styled.contains("display:none") || styled.contains("visibility:hidden")
}
