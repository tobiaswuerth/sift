use crate::num::{at, thin};
use crate::place::Place;
use crate::words::{clipped, last_end};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading(u8),
    Paragraph,
    Code,
    Item,
    Table,
}

pub const BYTE_ORDER_MARK: char = '\u{feff}';
const PARAGRAPH_TAG: u8 = 0;
const CODE_TAG: u8 = 1;
const ITEM_TAG: u8 = 2;
const TABLE_TAG: u8 = 3;
const HEADING_BASE: u8 = 10;
const HIGHEST_HEADING: u8 = 1;
const DEEPEST_HEADING: u8 = 6;
pub const MOST_HEADING: usize = 200;
const HEADING_WINDOW: usize = 2 * MOST_HEADING;

impl Kind {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Paragraph => PARAGRAPH_TAG,
            Self::Code => CODE_TAG,
            Self::Item => ITEM_TAG,
            Self::Table => TABLE_TAG,
            Self::Heading(level) => HEADING_BASE.saturating_add(level),
        }
    }

    #[must_use]
    pub const fn of(tag: u8) -> Option<Self> {
        match tag {
            PARAGRAPH_TAG => Some(Self::Paragraph),
            CODE_TAG => Some(Self::Code),
            ITEM_TAG => Some(Self::Item),
            TABLE_TAG => Some(Self::Table),
            _ => match tag.checked_sub(HEADING_BASE) {
                Some(level) if level >= HIGHEST_HEADING && level <= DEEPEST_HEADING => Some(Self::Heading(level)),
                _ => None,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub first_line: u32,
    pub last_line: u32,
    pub place: Option<Place>,
    pub marked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Converted {
    text: String,
    starts: Box<[u32]>,
    blocks: Box<[Block]>,
    signed: bool,
}

impl Converted {
    #[must_use]
    pub fn laid(text: &str) -> Self {
        let lines = text.trim_start_matches(BYTE_ORDER_MARK).split('\n').map(|line| line.trim_end_matches('\r'));
        let joined = lines.collect::<Vec<_>>().join("\n");
        let after =
            joined.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').map(|(place, _)| place.saturating_add(1));
        let starts = std::iter::once(0).chain(after).filter(|start| *start < joined.len()).map(thin).collect();
        Self { text: joined, starts, blocks: Box::default(), signed: false }
    }

    #[must_use]
    pub fn blocked(mut self, mut blocks: Vec<Block>) -> Self {
        let lines = self.lines();
        blocks.retain(|block| block.first_line <= lines);
        for block in &mut blocks {
            block.last_line = block.last_line.min(lines);
        }
        blocks.sort_by_key(|block| block.first_line);
        self.blocks = blocks.into_boxed_slice();
        self
    }

    #[must_use]
    pub fn lines(&self) -> u32 {
        thin(self.starts.len())
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    #[must_use]
    pub fn start(&self, line: u32) -> usize {
        let start = line.checked_sub(1).and_then(|before| self.starts.get(at(before)));
        start.map_or(self.text.len(), |start| at(*start))
    }

    #[must_use]
    pub fn span(&self, first: u32, last: u32) -> &str {
        let lines = self.text.get(self.start(first)..self.start(last.saturating_add(1))).unwrap_or_default();
        lines.strip_suffix('\n').unwrap_or(lines)
    }

    #[must_use]
    pub fn line_at(&self, offset: usize) -> u32 {
        thin(self.starts.partition_point(|start| at(*start) <= offset))
    }

    #[must_use]
    pub fn title(&self, block: &Block) -> String {
        shortened(heading(self, block))
    }

    #[must_use]
    pub fn unders(&self, lines: &[u32]) -> Vec<Vec<String>> {
        let blocks = self.blocks.iter();
        let titled = blocks.filter_map(|block| match block.kind {
            Kind::Heading(level) => Some((level, block.first_line, self.title(block))),
            Kind::Paragraph | Kind::Code | Kind::Item | Kind::Table => None,
        });
        let titled: Vec<_> = titled.collect();
        let headings = titled.iter().map(|(level, line, title)| Heading { level: *level, line: *line, title });
        paths(headings, lines)
    }
}

fn shortened(heading: &str) -> String {
    if heading.len() <= MOST_HEADING {
        return heading.to_owned();
    }
    let window = heading.get(..heading.floor_char_boundary(HEADING_WINDOW)).unwrap_or(heading);
    clipped(heading, last_end(window, MOST_HEADING).unwrap_or_default())
}

#[must_use]
pub fn heading<'a>(converted: &'a Converted, block: &Block) -> &'a str {
    let text = converted.span(block.first_line, block.first_line).trim();
    if !converted.signed {
        return text;
    }
    let text = text.trim_start_matches('#').trim();
    let closed = text.trim_end_matches('#');
    if closed.is_empty() || closed.ends_with([' ', '\t']) { closed.trim_end() } else { text }
}

#[must_use]
pub(crate) fn signed(converted: Converted) -> Converted {
    Converted { signed: true, ..converted }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading<'a> {
    pub level: u8,
    pub line: u32,
    pub title: &'a str,
}

#[must_use]
pub fn paths<'a>(headings: impl Iterator<Item = Heading<'a>>, lines: &[u32]) -> Vec<Vec<String>> {
    let mut order: Vec<(u32, usize)> = lines.iter().copied().zip(0..).collect();
    order.sort_unstable();
    let mut found = Vec::with_capacity(lines.len());
    let (mut stack, mut headings): (Vec<(u8, &str)>, _) = (Vec::new(), headings.peekable());
    for (line, index) in order {
        while let Some(heading) = headings.next_if(|heading| heading.line <= line) {
            stack.retain(|(above, _)| *above < heading.level);
            stack.push((heading.level, heading.title));
        }
        found.push((index, stack.iter().map(|(_, title)| (*title).to_owned()).collect::<Vec<String>>()));
    }
    found.sort_unstable_by_key(|(index, _)| *index);
    found.into_iter().map(|(_, path)| path).collect()
}

#[must_use]
pub fn headed(under: &[impl AsRef<str>], text: &str) -> String {
    let path = under.iter().map(AsRef::as_ref).collect::<Vec<&str>>().join(" > ");
    if path.is_empty() { text.to_owned() } else { format!("{path}\n{text}") }
}

#[must_use]
pub fn key(read: &str) -> [u8; 16] {
    crate::hash::ContentHash::of(read.as_bytes()).short().to_le_bytes()
}

#[must_use]
pub fn told(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[must_use]
pub fn decoded(bytes: &[u8]) -> Option<String> {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => present(std::str::from_utf8(rest)).map(str::to_owned),
        [0xFF, 0xFE, 0x00, 0x00, ..] => None,
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => present(std::str::from_utf8(bytes)).map(str::to_owned),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let units = pairs.iter().map(|pair| unit(*pair));
    present(char::decode_utf16(units).collect::<Result<String, _>>())
}

fn present<T, E>(result: Result<T, E>) -> Option<T> {
    result.ok()
}
