use super::draft::{RtfEnding, RtfShape};
use crate::raised::RunHeight;

const MAC_PAGE: u32 = 10_000;
const DOS_PAGE: u32 = 437;
const DOS_LATIN_PAGE: u32 = 850;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfDestination {
    Shown,
    Skipped,
    Fonts,
    Styles,
    Instruction,
    Marker,
    Note,
    Markup,
    Picture,
    Property,
    PropertyName,
    PropertyValue,
}

impl RtfDestination {
    pub(super) const fn is_drawn(self) -> bool {
        self.is_shown() || matches!(self, Self::Marker)
    }

    pub(super) const fn is_shown(self) -> bool {
        matches!(self, Self::Shown | Self::Note)
    }

    pub(super) const fn within(self, outer: Self) -> Option<Self> {
        match (self, outer) {
            (Self::PropertyName | Self::PropertyValue, Self::Property) | (Self::Property, Self::Picture) => Some(self),
            (Self::PropertyName | Self::PropertyValue, _) => None,
            (Self::Skipped, _) | (Self::Picture, Self::PropertyName | Self::PropertyValue) => Some(Self::Skipped),
            (_, Self::Shown | Self::Note) => Some(self),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfMark {
    Hidden,
    Quiet,
    Height(RunHeight),
    Reset,
    Skips,
    Page(u32),
    Web,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfNumbered {
    Font,
    Style,
    Level,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfDeclared {
    Usual,
    Chosen,
    Charset,
    Paged,
    Binary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfChange {
    Enter(RtfDestination),
    Say(&'static str),
    Shape(RtfShape),
    Mark(RtfMark),
    Number(RtfNumbered),
    Declare(RtfDeclared),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RtfAct {
    Spell,
    End(RtfEnding),
    Change(RtfChange),
}

struct RtfKnown {
    name: &'static str,
    act: RtfAct,
}

const RTF_SKIPPED: &[&str] = &[
    "colortbl",
    "info",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "objdata",
    "objclass",
    "objname",
    "tc",
    "xe",
    "rxe",
    "txe",
    "nonshppict",
    "shprslt",
];

const RTF_KNOWN: &[RtfKnown] = &[
    RtfKnown { name: "fonttbl", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Fonts)) },
    RtfKnown { name: "stylesheet", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Styles)) },
    RtfKnown { name: "fldinst", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Instruction)) },
    RtfKnown { name: "listtext", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Marker)) },
    RtfKnown { name: "pntext", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Marker)) },
    RtfKnown { name: "footnote", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Note)) },
    RtfKnown { name: "shptxt", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Note)) },
    RtfKnown { name: "htmltag", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Markup)) },
    RtfKnown { name: "shpinst", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Shown)) },
    RtfKnown { name: "shppict", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Shown)) },
    RtfKnown { name: "pict", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Picture)) },
    RtfKnown { name: "picprop", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Picture)) },
    RtfKnown { name: "sp", act: RtfAct::Change(RtfChange::Enter(RtfDestination::Property)) },
    RtfKnown { name: "sn", act: RtfAct::Change(RtfChange::Enter(RtfDestination::PropertyName)) },
    RtfKnown { name: "sv", act: RtfAct::Change(RtfChange::Enter(RtfDestination::PropertyValue)) },
    RtfKnown { name: "tab", act: RtfAct::Change(RtfChange::Say("\t")) },
    RtfKnown { name: "nestcell", act: RtfAct::Change(RtfChange::Say("\t")) },
    RtfKnown { name: "nestrow", act: RtfAct::Change(RtfChange::Say("\n")) },
    RtfKnown { name: "line", act: RtfAct::Change(RtfChange::Say("\n")) },
    RtfKnown { name: "page", act: RtfAct::Change(RtfChange::Say("\n")) },
    RtfKnown { name: "column", act: RtfAct::Change(RtfChange::Say("\n")) },
    RtfKnown { name: "emdash", act: RtfAct::Change(RtfChange::Say("\u{2014}")) },
    RtfKnown { name: "endash", act: RtfAct::Change(RtfChange::Say("\u{2013}")) },
    RtfKnown { name: "emspace", act: RtfAct::Change(RtfChange::Say(" ")) },
    RtfKnown { name: "enspace", act: RtfAct::Change(RtfChange::Say(" ")) },
    RtfKnown { name: "qmspace", act: RtfAct::Change(RtfChange::Say(" ")) },
    RtfKnown { name: "bullet", act: RtfAct::Change(RtfChange::Say("\u{2022}")) },
    RtfKnown { name: "lquote", act: RtfAct::Change(RtfChange::Say("\u{2018}")) },
    RtfKnown { name: "rquote", act: RtfAct::Change(RtfChange::Say("\u{2019}")) },
    RtfKnown { name: "ldblquote", act: RtfAct::Change(RtfChange::Say("\u{201c}")) },
    RtfKnown { name: "rdblquote", act: RtfAct::Change(RtfChange::Say("\u{201d}")) },
    RtfKnown { name: "par", act: RtfAct::End(RtfEnding::Paragraph) },
    RtfKnown { name: "sect", act: RtfAct::End(RtfEnding::Paragraph) },
    RtfKnown { name: "cell", act: RtfAct::End(RtfEnding::Cell) },
    RtfKnown { name: "row", act: RtfAct::End(RtfEnding::Row) },
    RtfKnown { name: "pard", act: RtfAct::Change(RtfChange::Shape(RtfShape::Plain)) },
    RtfKnown { name: "intbl", act: RtfAct::Change(RtfChange::Shape(RtfShape::Tabled)) },
    RtfKnown { name: "ls", act: RtfAct::Change(RtfChange::Shape(RtfShape::Listed)) },
    RtfKnown { name: "v", act: RtfAct::Change(RtfChange::Mark(RtfMark::Hidden)) },
    RtfKnown { name: "deleted", act: RtfAct::Change(RtfChange::Mark(RtfMark::Hidden)) },
    RtfKnown { name: "super", act: RtfAct::Change(RtfChange::Mark(RtfMark::Height(RunHeight::Raised))) },
    RtfKnown { name: "sub", act: RtfAct::Change(RtfChange::Mark(RtfMark::Height(RunHeight::Level))) },
    RtfKnown { name: "nosupersub", act: RtfAct::Change(RtfChange::Mark(RtfMark::Height(RunHeight::Level))) },
    RtfKnown { name: "htmlrtf", act: RtfAct::Change(RtfChange::Mark(RtfMark::Quiet)) },
    RtfKnown { name: "plain", act: RtfAct::Change(RtfChange::Mark(RtfMark::Reset)) },
    RtfKnown { name: "uc", act: RtfAct::Change(RtfChange::Mark(RtfMark::Skips)) },
    RtfKnown { name: "u", act: RtfAct::Spell },
    RtfKnown { name: "mac", act: RtfAct::Change(RtfChange::Mark(RtfMark::Page(MAC_PAGE))) },
    RtfKnown { name: "pc", act: RtfAct::Change(RtfChange::Mark(RtfMark::Page(DOS_PAGE))) },
    RtfKnown { name: "pca", act: RtfAct::Change(RtfChange::Mark(RtfMark::Page(DOS_LATIN_PAGE))) },
    RtfKnown { name: "fromhtml", act: RtfAct::Change(RtfChange::Mark(RtfMark::Web)) },
    RtfKnown { name: "f", act: RtfAct::Change(RtfChange::Number(RtfNumbered::Font)) },
    RtfKnown { name: "s", act: RtfAct::Change(RtfChange::Number(RtfNumbered::Style)) },
    RtfKnown { name: "outlinelevel", act: RtfAct::Change(RtfChange::Number(RtfNumbered::Level)) },
    RtfKnown { name: "ansicpg", act: RtfAct::Change(RtfChange::Declare(RtfDeclared::Usual)) },
    RtfKnown { name: "deff", act: RtfAct::Change(RtfChange::Declare(RtfDeclared::Chosen)) },
    RtfKnown { name: "fcharset", act: RtfAct::Change(RtfChange::Declare(RtfDeclared::Charset)) },
    RtfKnown { name: "cpg", act: RtfAct::Change(RtfChange::Declare(RtfDeclared::Paged)) },
    RtfKnown { name: "bin", act: RtfAct::Change(RtfChange::Declare(RtfDeclared::Binary)) },
];

pub(super) fn act(name: &str) -> Option<RtfAct> {
    if RTF_SKIPPED.contains(&name) {
        return Some(RtfAct::Change(RtfChange::Enter(RtfDestination::Skipped)));
    }
    RTF_KNOWN.iter().find(|known| known.name == name).map(|known| known.act)
}
