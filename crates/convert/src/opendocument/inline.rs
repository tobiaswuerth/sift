use std::io::Read;

use sift_core::num::far;
use sift_core::text::Kind;

use super::held::HeldText;
use super::label::OpenLabel;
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
const OPEN_HOLDERS: &[&str] = &[
    "document",
    "document-content",
    "body",
    "text",
    "spreadsheet",
    "presentation",
    "drawing",
    "chart",
    "image",
    "forms",
];
const ASIDE_COST: usize = 48;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenSaid {
    Words(Kind),
    Picture,
}

impl OpenSaid {
    pub(super) const fn kind(self) -> Kind {
        match self {
            Self::Words(kind) => kind,
            Self::Picture => Kind::Paragraph,
        }
    }
}

pub(super) struct OpenAside {
    pub(super) said: OpenSaid,
    pub(super) text: String,
}

#[derive(Default)]
pub(super) struct Inline {
    pub(super) text: String,
    pub(super) asides: Vec<OpenAside>,
}

impl Inline {
    pub(super) fn weight(&self) -> usize {
        let beside =
            |total: usize, aside: &OpenAside| total.saturating_add(aside.text.len()).saturating_add(ASIDE_COST);
        self.asides.iter().fold(self.text.len(), beside)
    }

    pub(super) fn read<R: Read>(
        &mut self,
        events: &mut Events<R>,
        styles: &OpenStyles,
        held: &HeldText,
    ) -> Result<(), ConvertFault> {
        let first = self.asides.len();
        let mut label = OpenLabel::default();
        loop {
            match events.next()? {
                Event::End => return label.told().map_or(Ok(()), |told| self.describe(first, told, held)),
                Event::Text(text) => self.write(&text, held)?,
                Event::Start(element) if OpenLabel::named(&element) => label.read(events, &element)?,
                Event::Start(element) => self.enter(events, styles, held, &element)?,
            }
        }
    }

    fn write(&mut self, text: &str, held: &HeldText) -> Result<(), ConvertFault> {
        held.take(text.len())?;
        self.text.push_str(text);
        Ok(())
    }

    fn describe(&mut self, first: usize, told: String, held: &HeldText) -> Result<(), ConvertFault> {
        held.take(told.len().saturating_add(ASIDE_COST))?;
        self.asides.insert(first, OpenAside { said: OpenSaid::Picture, text: told });
        Ok(())
    }

    fn enter<R: Read>(
        &mut self,
        events: &mut Events<R>,
        styles: &OpenStyles,
        held: &HeldText,
        element: &Tag,
    ) -> Result<(), ConvertFault> {
        if passed_over(element, styles) {
            return events.skip();
        }
        if let Some(sign) = sign(element) {
            self.write(&sign, held)?;
            return events.skip();
        }
        if !paragraph(element) {
            return self.read(events, styles, held);
        }
        held.take(ASIDE_COST)?;
        let mut aside = Self::default();
        aside.read(events, styles, held)?;
        self.asides.push(OpenAside { said: OpenSaid::Words(Kind::Paragraph), text: aside.text });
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
    let drawn = element.space() == Namespace::OpenPicture || element.is(Namespace::OpenDrawing, "image-map");
    let wordless = element.space() == Namespace::OpenOffice && !OPEN_HOLDERS.contains(&element.name());
    unshown || veiled || concealed || drawn || wordless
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
