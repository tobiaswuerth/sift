use std::fmt;
use std::io::Read;

use sift_core::num::at;

use super::calendar::Epoch;
use super::format::Code;
use super::reference::number;
use super::rich::{MOST_CELL_BYTES, rich, unescaped};
use super::shared::Strings;
use super::styles::Styles;
use crate::fault::ConvertFault;
use crate::grid::reference::Spot;
use crate::office::xml::{Events, Namespace, Tag};

const SHOWN_TRUE: &str = "TRUE";
const SHOWN_FALSE: &str = "FALSE";

pub(super) struct Book<'b> {
    pub(super) strings: &'b Strings,
    pub(super) styles: &'b Styles,
    pub(super) epoch: Epoch,
}

pub(super) struct Address<'a> {
    pub(super) sheet: &'a str,
    pub(super) spot: Spot,
}

impl fmt::Display for Address<'_> {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(shown, "cell {} of sheet `{}`", self.spot, self.sheet)
    }
}

#[derive(Default)]
struct Contained {
    value: Option<String>,
    inline: Option<String>,
}

pub(super) fn shown<R: Read>(
    events: &mut Events<R>,
    element: &Tag,
    book: &Book<'_>,
    address: &Address<'_>,
) -> Result<Option<String>, ConvertFault> {
    let kind = element.attribute(Namespace::Unbound, "t").unwrap_or("n");
    let code = code(element, book, address)?;
    let contained = contained(events, address)?;
    let value = contained.value.filter(|value| !value.trim().is_empty());
    let text = match kind {
        "s" => value.map(|value| shared(&value, book, address)).transpose()?.map(|text| code.text(text)),
        "inlineStr" => contained.inline.map(|text| code.text(&text)),
        "str" => value.map(|value| code.text(&unescaped(&value))),
        "b" => value.map(|value| boolean(&value, address)).transpose()?,
        "e" | "d" => value,
        _ => value.map(|value| figure(&value, code, book.epoch, address)).transpose()?,
    };
    Ok(text.filter(|text| !text.trim().is_empty()))
}

fn code<'b>(element: &Tag, book: &Book<'b>, address: &Address<'_>) -> Result<&'b Code, ConvertFault> {
    let written = element.attribute(Namespace::Unbound, "s").unwrap_or("0");
    let style = number(written).map(at);
    style.and_then(|style| book.styles.code(style)).ok_or_else(|| {
        ConvertFault::Refused(format!("the {address} names the style `{written}`, which the workbook does not define"))
    })
}

fn contained<R: Read>(events: &mut Events<R>, address: &Address<'_>) -> Result<Contained, ConvertFault> {
    let long = || ConvertFault::Refused(format!("the {address} holds more than {MOST_CELL_BYTES} bytes"));
    let mut contained = Contained::default();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "v") {
            let value = events.text()?;
            if value.len() > MOST_CELL_BYTES {
                return Err(long());
            }
            contained.value = Some(value);
        } else if child.is(Namespace::Sheet, "is") {
            contained.inline = Some(rich(events, &long)?);
        } else {
            events.skip()?;
        }
    }
    Ok(contained)
}

fn shared<'b>(value: &str, book: &Book<'b>, address: &Address<'_>) -> Result<&'b str, ConvertFault> {
    let index = number(value).ok_or_else(|| {
        ConvertFault::Refused(format!("the {address} names shared text `{value}`, which the converter cannot read"))
    })?;
    book.strings.get(at(index)).ok_or_else(|| {
        ConvertFault::Refused(format!("the {address} names shared text `{value}`, which the workbook does not hold"))
    })
}

fn boolean(value: &str, address: &Address<'_>) -> Result<String, ConvertFault> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => Ok(SHOWN_TRUE.to_owned()),
        "0" | "false" => Ok(SHOWN_FALSE.to_owned()),
        _ => Err(ConvertFault::Refused(format!(
            "the boolean {address} holds `{value}`, which the converter cannot read"
        ))),
    }
}

fn figure(value: &str, code: &Code, epoch: Epoch, address: &Address<'_>) -> Result<String, ConvertFault> {
    let unreadable = |reason: &str| {
        ConvertFault::Refused(format!(
            "the number {address} holds `{value}`, which the converter cannot read: {reason}"
        ))
    };
    let number = value.trim().parse::<f64>().map_err(|error| unreadable(&error.to_string()))?;
    if !number.is_finite() {
        return Err(unreadable("it is no finite number"));
    }
    Ok(code.number(number, epoch))
}
