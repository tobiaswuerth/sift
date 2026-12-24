use sift_core::text::Kind;
use sift_proto::block::Piece;

use super::elements::OpenElements;
use super::entities::plain;
use super::grid::Said;
use super::markup::Began;
use super::nesting::Nesting;
use super::shapes::{Effect, effect, is_void};
use crate::blocks::Blocks;
use crate::fault::ConvertFault;

const BOXES: [&str; 3] = ["svg", "select", "iframe"];
const DIALOG: &str = "dialog";
const ALWAYS_SHOWN: &[&str] = &["html", "body"];

#[derive(Default)]
pub(super) struct Webpage {
    blocks: Blocks,
    text: String,
    gap: bool,
    kind: Option<Kind>,
    elements: OpenElements,
    title: String,
    tables: Nesting,
}

impl Webpage {
    pub(super) fn say(&mut self, said: &str) {
        if self.elements.hides() {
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
        !self.elements.hides()
    }

    pub(super) fn open(&mut self, element: &Began<'_>) -> Result<(), ConvertFault> {
        self.elements.make_way_for(element.name);
        let found = effect(element.name);
        let empty = is_void(element.name) || element.closes_itself();
        let hides = !self.elements.hides() && (found == Effect::Skip || hidden(element));
        if hides && !empty {
            if within_a_line(found) {
                make_room(&mut self.text, &mut self.gap, element.name);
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
            Effect::Line => turn(&mut self.text, &mut self.gap),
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
            Effect::Break | Effect::Paragraph => {
                let begun = self.kind.filter(|_| self.text.trim().is_empty());
                self.end()?;
                self.kind = begun.or_else(|| kind_of(found));
            }
            Effect::Heading(_) | Effect::Item | Effect::Code => {
                self.end()?;
                self.kind = kind_of(found);
            }
            Effect::Skip | Effect::Flows => {}
        }
        Ok(())
    }

    pub(super) fn close(&mut self, name: &str) -> Result<(), ConvertFault> {
        if !self.elements.close(name) {
            return Ok(());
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
            Effect::Line => {
                turn(&mut self.text, &mut self.gap);
                Ok(())
            }
            Effect::Table | Effect::Skip | Effect::Picture | Effect::Flows => Ok(()),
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

const fn within_a_line(found: Effect) -> bool {
    matches!(found, Effect::Skip | Effect::Line | Effect::Picture | Effect::Flows)
}

fn make_room(text: &mut String, gap: &mut bool, name: &str) {
    if BOXES.iter().any(|known| name.eq_ignore_ascii_case(known)) {
        spell(text, gap, ' ');
    }
}

fn turn(text: &mut String, gap: &mut bool) {
    *gap = false;
    text.push('\n');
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
    let style = element.attribute("style").unwrap_or_default();
    let hides = |property: &str, values: &[&str]| {
        let declared = style.split(';').filter_map(|declared| declared.split_once(':'));
        let last = declared.rev().find(|(name, _)| name.trim().eq_ignore_ascii_case(property));
        let value = last.map_or("", |(_, value)| value.split('!').next().unwrap_or_default().trim());
        values.iter().any(|hiding| value.eq_ignore_ascii_case(hiding))
    };
    let shut = element.name.eq_ignore_ascii_case(DIALOG) && element.attribute("open").is_none();
    shut || element.attribute("hidden").is_some()
        || hides("display", &["none"])
        || hides("visibility", &["hidden", "collapse"])
}
