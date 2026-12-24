use std::io::Read;

use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace};
use crate::raised::RunHeight;

pub(super) const MOST_CELL_BYTES: usize = 256 << 10;
const ESCAPE_OPEN: &str = "_x";
const ESCAPE_CLOSE: &str = "_";
const ESCAPE_FIGURES: usize = 4;
const HEXADECIMAL: u32 = 16;

pub(super) fn rich<R: Read>(events: &mut Events<R>, long: &dyn Fn() -> ConvertFault) -> Result<String, ConvertFault> {
    let mut written = String::new();
    gather(events, &mut written, long)?;
    Ok(written)
}

fn gather<R: Read>(
    events: &mut Events<R>,
    written: &mut String,
    long: &dyn Fn() -> ConvertFault,
) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "t") {
            add(written, &unescaped(&events.text()?), long)?;
        } else if child.is(Namespace::Sheet, "r") {
            read_run(events, written, long)?;
        } else {
            events.skip()?;
        }
    }
    Ok(())
}

fn add(written: &mut String, said: &str, long: &dyn Fn() -> ConvertFault) -> Result<(), ConvertFault> {
    written.push_str(said);
    if written.len() > MOST_CELL_BYTES { Err(long()) } else { Ok(()) }
}

fn read_run<R: Read>(
    events: &mut Events<R>,
    written: &mut String,
    long: &dyn Fn() -> ConvertFault,
) -> Result<(), ConvertFault> {
    let mut height = RunHeight::Level;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "t") {
            let said = unescaped(&events.text()?);
            let shown = height.written(written, &said).into_owned();
            add(written, &shown, long)?;
        } else if child.is(Namespace::Sheet, "rPr") {
            height = read_height(events)?;
        } else {
            events.skip()?;
        }
    }
    Ok(())
}

fn read_height<R: Read>(events: &mut Events<R>) -> Result<RunHeight, ConvertFault> {
    let mut height = RunHeight::Level;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "vertAlign") {
            height = RunHeight::of(child.attribute(Namespace::Unbound, "val"));
        }
        events.skip()?;
    }
    Ok(height)
}

pub(super) fn unescaped(written: &str) -> String {
    let mut text = String::with_capacity(written.len());
    let mut rest = written;
    while let Some((before, after)) = rest.find(ESCAPE_OPEN).and_then(|at| rest.split_at_checked(at)) {
        text.push_str(before);
        let decoded = escaped(after);
        text.push(decoded.unwrap_or('_'));
        let used =
            if decoded.is_some() { ESCAPE_OPEN.len().saturating_add(ESCAPE_FIGURES).saturating_add(1) } else { 1 };
        rest = after.get(used..).unwrap_or_default();
    }
    text.push_str(rest);
    text
}

fn escaped(text: &str) -> Option<char> {
    let figures = text.get(ESCAPE_OPEN.len()..ESCAPE_OPEN.len().saturating_add(ESCAPE_FIGURES))?;
    let closed = text.get(ESCAPE_OPEN.len().saturating_add(ESCAPE_FIGURES)..)?.starts_with(ESCAPE_CLOSE);
    let value = figures
        .chars()
        .try_fold(0_u32, |value, figure| value.checked_mul(HEXADECIMAL)?.checked_add(figure.to_digit(HEXADECIMAL)?))?;
    char::from_u32(value).filter(|_| closed)
}
