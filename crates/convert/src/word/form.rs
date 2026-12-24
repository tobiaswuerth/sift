use std::io::Read;

use sift_core::num::at;

use super::numbering::figure;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};
use crate::symbols::{TICKED, UNTICKED};

const MOST_CHOICES: usize = 1 << 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldPart {
    Instruction,
    Answer,
}

pub(super) struct FieldTrail {
    open: Vec<FieldPart>,
    asking: usize,
}

impl FieldTrail {
    pub(super) const fn new() -> Self {
        Self { open: Vec::new(), asking: 0 }
    }

    pub(super) fn turn(&mut self, mark: &Tag) {
        match mark.attribute(Namespace::Word, "fldCharType") {
            Some("begin") => {
                self.open.push(FieldPart::Instruction);
                self.asking = self.asking.saturating_add(1);
            }
            Some("separate") => {
                self.close();
                self.open.push(FieldPart::Answer);
            }
            Some("end") => self.close(),
            _ => {}
        }
    }

    fn close(&mut self) {
        if self.open.pop() == Some(FieldPart::Instruction) {
            self.asking = self.asking.saturating_sub(1);
        }
    }

    pub(super) fn conceals(&self) -> bool {
        self.asking > usize::from(self.open.last() == Some(&FieldPart::Instruction))
    }
}

pub(super) fn read_field<R: Read>(events: &mut Events<R>, element: &Tag) -> Result<Option<String>, ConvertFault> {
    if element.is(Namespace::Word, "checkBox") {
        return read_tick(events).map(|sign| Some(sign.to_string()));
    }
    if element.is(Namespace::Word, "ddList") {
        return read_choice(events).map(Some);
    }
    Ok(None)
}

fn read_tick<R: Read>(events: &mut Events<R>) -> Result<char, ConvertFault> {
    let (mut checked, mut usual) = (None, None);
    while let Some(child) = events.child()? {
        let on = Some(child.on(Namespace::Word, "val"));
        match child.name() {
            "checked" => checked = on,
            "default" => usual = on,
            _ => {}
        }
        events.skip()?;
    }
    Ok(if checked.or(usual) == Some(true) { TICKED } else { UNTICKED })
}

fn read_choice<R: Read>(events: &mut Events<R>) -> Result<String, ConvertFault> {
    let (mut chosen, mut usual, mut entries) = (None, None, Vec::new());
    while let Some(child) = events.child()? {
        match child.name() {
            "result" => chosen = figure(&child, "val"),
            "default" => usual = figure(&child, "val"),
            "listEntry" if entries.len() < MOST_CHOICES => {
                entries.push(child.attribute(Namespace::Word, "val").unwrap_or_default().to_owned());
            }
            _ => {}
        }
        events.skip()?;
    }
    let place = at(chosen.or(usual).unwrap_or(0));
    Ok(entries.into_iter().nth(place).unwrap_or_default())
}
