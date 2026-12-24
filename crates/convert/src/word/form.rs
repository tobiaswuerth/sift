use std::io::Read;

use sift_core::num::at;

use super::numbering::figure;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};
use crate::symbols::{TICKED, UNTICKED};

const MOST_CHOICES: usize = 1 << 10;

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
