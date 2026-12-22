use std::io::Read;

use sift_core::num::far;

use super::styles::{OpenStyles, StyleFamily};
use crate::fault::ConvertFault;
use crate::office::xml::{Event, Events, Namespace, Tag};

const MOST_SPACES: usize = 1 << 10;
const OPEN_UNSHOWN: &[&str] = &[
    "note-citation",
    "ruby-text",
    "tracked-changes",
    "hidden-text",
    "hidden-paragraph",
    "page-number",
    "page-count",
    "script",
];
const OPEN_BYTES: &str = "binary-data";

#[derive(Default)]
pub(super) struct Inline {
    pub(super) text: String,
    pub(super) asides: Vec<String>,
}

impl Inline {
    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>, styles: &OpenStyles) -> Result<(), ConvertFault> {
        loop {
            match events.next()? {
                Event::End => return Ok(()),
                Event::Text(text) => self.text.push_str(&text),
                Event::Start(element) => self.enter(events, styles, &element)?,
            }
        }
    }

    fn enter<R: Read>(
        &mut self,
        events: &mut Events<R>,
        styles: &OpenStyles,
        element: &Tag,
    ) -> Result<(), ConvertFault> {
        if passed_over(element, styles) {
            return events.skip();
        }
        if let Some(sign) = sign(element) {
            self.text.push_str(&sign);
            return events.skip();
        }
        if !paragraph(element) {
            return self.read(events, styles);
        }
        let mut aside = Self::default();
        aside.read(events, styles)?;
        self.asides.push(aside.text);
        self.asides.append(&mut aside.asides);
        Ok(())
    }
}

pub(super) fn paragraph(element: &Tag) -> bool {
    element.is(Namespace::OpenText, "p") || element.is(Namespace::OpenText, "h")
}

pub(super) fn passed_over(element: &Tag, styles: &OpenStyles) -> bool {
    let unshown = element.space() == Namespace::OpenText && OPEN_UNSHOWN.contains(&element.name());
    let veiled = styles.hides(StyleFamily::Span, element) || styles.hides(StyleFamily::Paragraph, element);
    let concealed = element.attribute(Namespace::OpenText, "display") == Some("none");
    let described = element.space() == Namespace::OpenPicture;
    let wordless = element.is(Namespace::OpenOffice, "annotation") || element.is(Namespace::OpenOffice, OPEN_BYTES);
    unshown || veiled || concealed || described || wordless
}

fn sign(element: &Tag) -> Option<String> {
    if element.space() != Namespace::OpenText {
        return None;
    }
    match element.name() {
        "tab" => Some("\t".to_owned()),
        "line-break" => Some("\n".to_owned()),
        "s" => Some(" ".repeat(far(u64::from(counted(element, Namespace::OpenText, "c"))).min(MOST_SPACES))),
        _ => None,
    }
}

fn counted(element: &Tag, space: Namespace, name: &str) -> u32 {
    element.attribute(space, name).map_or(Ok(1), |times| times.trim().parse::<u32>()).unwrap_or(1)
}

pub(super) fn repeated(element: &Tag, space: Namespace, name: &str) -> u32 {
    counted(element, space, name).max(1)
}
