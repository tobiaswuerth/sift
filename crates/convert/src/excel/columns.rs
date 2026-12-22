use std::io::Read;

use crate::fault::ConvertFault;
use crate::grid::hidden::Hidden;
use crate::grid::reference::column;
use crate::office::xml::{Events, Namespace, Tag};

pub(super) fn read<R: Read>(hidden: &mut Hidden, events: &mut Events<R>) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "col") && child.flagged(Namespace::Unbound, "hidden") {
            hide(hidden, &child)?;
        }
        events.skip()?;
    }
    Ok(())
}

fn hide(hidden: &mut Hidden, element: &Tag) -> Result<(), ConvertFault> {
    let bound = |name: &str| element.attribute(Namespace::Unbound, name).and_then(column);
    let band = bound("min").zip(bound("max")).filter(|(first, last)| first <= last);
    let (first, last) = band.ok_or_else(|| {
        let written = |name: &str| element.attribute(Namespace::Unbound, name).unwrap_or_default().to_owned();
        ConvertFault::Refused(format!(
            "a hidden column range cannot be read: it runs from `{}` to `{}`",
            written("min"),
            written("max")
        ))
    })?;
    hidden.hide(first, last)
}
